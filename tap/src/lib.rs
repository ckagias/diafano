//! Diafano's taskbar helper. `InitializeXamlDiagnosticsEx` loads this DLL into explorer.exe.
//!
//! It watches the taskbar's XAML tree for the `BackgroundFill` and `BackgroundStroke` (the
//! line) rectangles inside each `Taskbar.TaskbarFrame`, and shows or hides them per taskbar as
//! diafano.exe asks, so the window's accent (set by diafano.exe) shows through. When the
//! diafano.exe process that injected it ends, for any reason (quit, crash, killed), it puts
//! everything back.
//!
//! diafano.exe talks to it by posting `WM_SET_LOOK` to every message-only window of class
//! `DiafanoTap`: there is one per explorer UI thread that holds a taskbar.
//!
//! This code runs inside explorer.exe: it must never panic.

#![allow(non_snake_case)]

mod log;
mod xaml;

use core::ffi::c_void;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, Once};

use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_INVALIDARG, E_NOTIMPL, E_POINTER, HINSTANCE,
    HWND, LPARAM, LRESULT, S_FALSE, S_OK, WPARAM,
};
use windows::Win32::System::Com::{CoTaskMemFree, IClassFactory, IClassFactory_Impl};
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleHandleExW,
};
use windows::Win32::System::Ole::{IObjectWithSite, IObjectWithSite_Impl};
use windows::Win32::System::Threading::{
    GetCurrentThreadId, INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CreateWindowExW, DefWindowProcW, DestroyWindow, GA_ROOT, GWLP_USERDATA,
    GetAncestor, GetWindowLongPtrW, HWND_MESSAGE, PostMessageW, RegisterClassW, SetWindowLongPtrW, WM_APP,
    WM_NCCREATE, WM_NCDESTROY, WNDCLASSW, WINDOW_EX_STYLE, WINDOW_STYLE,
};
use windows_core::{BOOL, BSTR, GUID, HRESULT, IUnknown, Interface, PCWSTR, Ref, implement, w};

use xaml::*;

/// Must match `CLSID_TAP` in the app.
pub const CLSID_TAP: GUID = GUID::from_u128(0x0706b608_1ca5_4cff_aa96_142cb2e8d0c5);

const WM_RESTORE: u32 = WM_APP + 1;
/// wparam: the taskbar window (0 for taskbars whose window is not known); lparam: `SHOW_*`.
/// Must match the app.
const WM_SET_LOOK: u32 = WM_APP + 2;
const SHOW_FILL: isize = 1;
const SHOW_LINE: isize = 2;
const CLASS_NAME: PCWSTR = w!("DiafanoTap");

/// Holds a COM pointer that is only used in ways XAML diagnostics allows across threads.
struct Shared<T>(T);
unsafe impl<T> Send for Shared<T> {}
unsafe impl<T> Sync for Shared<T> {}

#[unsafe(no_mangle)]
extern "system" fn DllGetClassObject(
    clsid: *const GUID,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    if clsid.is_null() || iid.is_null() || out.is_null() {
        return E_POINTER;
    }
    unsafe {
        *out = core::ptr::null_mut();
        if *clsid != CLSID_TAP {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let factory: IClassFactory = Factory.into();
        factory.query(iid, out)
    }
}

/// Explorer keeps this DLL loaded: unloading it while a callback could still run would crash it.
#[unsafe(no_mangle)]
extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        iid: *const GUID,
        out: *mut *mut c_void,
    ) -> windows_core::Result<()> {
        if !outer.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let tap: IObjectWithSite = Tap { site: Mutex::new(None) }.into();
        unsafe { tap.query(iid, out).ok() }
    }

    fn LockServer(&self, _lock: BOOL) -> windows_core::Result<()> {
        Ok(())
    }
}

#[implement(IObjectWithSite)]
struct Tap {
    site: Mutex<Option<Shared<IUnknown>>>,
}

impl IObjectWithSite_Impl for Tap_Impl {
    fn SetSite(&self, site: Ref<IUnknown>) -> windows_core::Result<()> {
        let Ok(site) = site.ok() else {
            if let Ok(mut slot) = self.site.lock() {
                *slot = None;
            }
            return Ok(());
        };

        let diagnostics: IXamlDiagnostics = site.cast()?;
        let service: IVisualTreeService2 = site.cast()?;

        let mut data = BSTR::new();
        unsafe { diagnostics.GetInitializationData(&mut data).ok()? };
        let owner: u32 = String::from_utf16_lossy(&data).trim().parse().map_err(|_| E_INVALIDARG)?;

        if let Ok(mut slot) = self.site.lock() {
            *slot = Some(Shared(site.clone()));
        }
        log::write(&format!("connected, owner {owner}"));

        let state = Arc::new(State {
            service: Shared(service),
            diagnostics: Shared(diagnostics),
            callback: Mutex::new(None),
            tree: Mutex::new(Tree::default()),
            looks: Mutex::new(Looks::default()),
        });
        let callback: IVisualTreeServiceCallback2 = Watcher { state: state.clone() }.into();
        if let Ok(mut slot) = state.callback.lock() {
            *slot = Some(Shared(callback.clone()));
        }

        // AdviseVisualTreeChange hangs if called on the thread that called SetSite.
        let advise_state = state.clone();
        let callback = Shared(callback);
        std::thread::spawn(move || unsafe {
            let callback = callback;
            let result = advise_state.service.0.AdviseVisualTreeChange(callback.0.as_raw());
            log::write(&format!("watching the visual tree: {}", result.message()));
        });

        std::thread::spawn(move || watch_owner(state, owner));
        Ok(())
    }

    fn GetSite(&self, iid: *const GUID, out: *mut *mut c_void) -> windows_core::Result<()> {
        if out.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { *out = core::ptr::null_mut() };
        let slot = self.site.lock().map_err(|_| E_NOTIMPL)?;
        match slot.as_ref() {
            Some(site) => unsafe { site.0.query(iid, out).ok() },
            None => Err(windows::Win32::Foundation::E_FAIL.into()),
        }
    }
}

struct State {
    service: Shared<IVisualTreeService2>,
    diagnostics: Shared<IXamlDiagnostics>,
    callback: Mutex<Option<Shared<IVisualTreeServiceCallback2>>>,
    tree: Mutex<Tree>,
    looks: Mutex<Looks>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Fill,
    Line,
}

impl Part {
    fn flag(self) -> isize {
        match self {
            Part::Fill => SHOW_FILL,
            Part::Line => SHOW_LINE,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Frame,
    Other,
}

/// The elements seen so far. Background rectangles wait as candidates until their ancestry
/// is known, in case an element is reported before the ones above it.
#[derive(Default)]
struct Tree {
    /// element -> (parent, kind)
    nodes: HashMap<InstanceHandle, (InstanceHandle, Kind)>,
    candidates: Vec<(InstanceHandle, Part)>,
    /// XAML root (a DesktopWindowXamlSource) -> its taskbar window, once looked up.
    roots: HashMap<InstanceHandle, usize>,
}

enum Ancestry {
    /// In a taskbar frame, under this root.
    InFrame(InstanceHandle),
    NotInFrame,
    Unknown,
}

impl Tree {
    fn ancestry(&self, mut handle: InstanceHandle) -> Ancestry {
        let mut in_frame = false;
        // A depth limit guards against a cycle from reused handles.
        for _ in 0..64 {
            match self.nodes.get(&handle) {
                Some(&(parent, kind)) => {
                    in_frame |= kind == Kind::Frame;
                    if parent == 0 {
                        return if in_frame { Ancestry::InFrame(handle) } else { Ancestry::NotInFrame };
                    }
                    handle = parent;
                }
                None => return Ancestry::Unknown,
            }
        }
        Ancestry::NotInFrame
    }

    /// Takes the candidates now known to be inside a taskbar frame, with their root.
    fn take_ready(&mut self) -> Vec<(InstanceHandle, Part, InstanceHandle)> {
        let mut ready = Vec::new();
        for (handle, part) in std::mem::take(&mut self.candidates) {
            match self.ancestry(handle) {
                Ancestry::InFrame(root) => ready.push((handle, part, root)),
                Ancestry::NotInFrame => {}
                Ancestry::Unknown => self.candidates.push((handle, part)),
            }
        }
        ready
    }
}

#[derive(Default)]
struct Looks {
    /// Set once the owner process has ended: nothing changes after that.
    done: bool,
    elements: Vec<Element>,
    /// One control window per UI thread: (thread id, window).
    windows: Vec<(u32, usize)>,
    /// What diafano.exe asked for, per taskbar window (0: any taskbar not listed).
    wanted: HashMap<usize, isize>,
    opacity: Option<u32>,
}

struct Element {
    handle: InstanceHandle,
    part: Part,
    taskbar: usize,
    /// The control window on the element's UI thread.
    window: usize,
    hidden: bool,
}

impl Looks {
    fn shows(&self, taskbar: usize, part: Part) -> bool {
        let wanted = self.wanted.get(&taskbar).or(self.wanted.get(&0)).copied().unwrap_or(0);
        wanted & part.flag() != 0
    }
}

#[implement(IVisualTreeServiceCallback2)]
struct Watcher {
    state: Arc<State>,
}

impl IVisualTreeServiceCallback_Impl for Watcher_Impl {
    unsafe fn OnVisualTreeChange(
        &self,
        relation: ParentChildRelation,
        element: VisualElement,
        mutation: i32,
    ) -> HRESULT {
        let state = &self.state;
        if mutation == MUTATION_REMOVE {
            if let Ok(mut tree) = state.tree.lock() {
                tree.nodes.remove(&element.Handle);
                tree.roots.remove(&element.Handle);
                tree.candidates.retain(|c| c.0 != element.Handle);
            }
            if let Ok(mut looks) = state.looks.lock() {
                looks.elements.retain(|e| e.handle != element.Handle);
            }
            return S_OK;
        }
        if mutation != MUTATION_ADD {
            return S_OK;
        }

        let ready = {
            let Ok(mut tree) = state.tree.lock() else { return S_OK };
            let kind = if wide_eq(element.Type, "Taskbar.TaskbarFrame") { Kind::Frame } else { Kind::Other };
            tree.nodes.insert(element.Handle, (relation.Parent, kind));
            if wide_eq(element.Type, "Windows.UI.Xaml.Shapes.Rectangle") {
                if wide_eq(element.Name, "BackgroundFill") {
                    tree.candidates.push((element.Handle, Part::Fill));
                } else if wide_eq(element.Name, "BackgroundStroke") {
                    tree.candidates.push((element.Handle, Part::Line));
                }
            }
            if tree.candidates.is_empty() { Vec::new() } else { tree.take_ready() }
        };
        for (handle, part, root) in ready {
            let taskbar = taskbar_of(state, root);
            track(state, handle, part, taskbar);
        }
        S_OK
    }
}

impl IVisualTreeServiceCallback2_Impl for Watcher_Impl {
    unsafe fn OnElementStateChanged(&self, _: InstanceHandle, _: i32, _: PCWSTR) -> HRESULT {
        S_OK
    }
}

/// The taskbar window a XAML root is drawn in, or 0 if it cannot be found.
fn taskbar_of(state: &State, root: InstanceHandle) -> usize {
    if let Some(&taskbar) = state.tree.lock().ok().as_ref().and_then(|t| t.roots.get(&root)) {
        return taskbar;
    }
    let taskbar = unsafe {
        let mut inspectable = core::ptr::null_mut();
        if state.diagnostics.0.GetIInspectableFromHandle(root, &mut inspectable).is_err() || inspectable.is_null() {
            0
        } else {
            let unknown = IUnknown::from_raw(inspectable);
            let mut window = HWND::default();
            match unknown.cast::<IDesktopWindowXamlSourceNative>() {
                Ok(source) if source.get_WindowHandle(&mut window).is_ok() => {
                    GetAncestor(window, GA_ROOT).0 as usize
                }
                _ => 0,
            }
        }
    };
    if let Ok(mut tree) = state.tree.lock() {
        tree.roots.insert(root, taskbar);
    }
    log::write(&format!("taskbar window {taskbar:x}"));
    taskbar
}

/// Starts following a background rectangle. Runs on its UI thread.
fn track(state: &Arc<State>, handle: InstanceHandle, part: Part, taskbar: usize) {
    let window = {
        let Ok(mut looks) = state.looks.lock() else { return };
        if looks.done || looks.elements.iter().any(|e| e.handle == handle) {
            return;
        }
        let Some(window) = control_window(state, &mut looks) else {
            log::write("could not make the control window");
            return;
        };
        looks.elements.push(Element { handle, part, taskbar, window, hidden: false });
        window
    };
    sync(state, window);
}

/// Brings every element on this window's thread in line with what was asked for.
/// No lock is held across the XAML calls, since XAML may call back into this thread.
fn sync(state: &State, window: usize) {
    let mut opacity = match state.looks.lock() {
        Ok(looks) => looks.opacity,
        Err(_) => return,
    };
    let changes: Vec<(InstanceHandle, bool)> = {
        let Ok(mut looks) = state.looks.lock() else { return };
        if looks.done {
            return;
        }
        let wanted: Vec<bool> = looks.elements.iter().map(|e| !looks.shows(e.taskbar, e.part)).collect();
        looks
            .elements
            .iter_mut()
            .zip(wanted)
            .filter(|(e, hide)| e.window == window && e.hidden != *hide)
            .map(|(e, hide)| {
                e.hidden = hide;
                (e.handle, hide)
            })
            .collect()
    };
    let service = &state.service.0;
    for (handle, hide) in changes {
        if opacity.is_none() {
            opacity = property_index(service, handle, "Opacity");
            if let (Some(index), Ok(mut looks)) = (opacity, state.looks.lock()) {
                looks.opacity = Some(index);
            }
        }
        let Some(index) = opacity else {
            log::write("no Opacity property");
            return;
        };
        let result = unsafe {
            if hide {
                let type_name = BSTR::from("Windows.Foundation.Double");
                let zero = BSTR::from("0");
                let mut value = 0;
                let created = service.CreateInstance(type_name.as_ptr(), zero.as_ptr(), &mut value);
                if created.is_ok() { service.SetProperty(handle, value, index) } else { created }
            } else {
                service.ClearProperty(handle, index)
            }
        };
        if result.is_err() {
            log::write(&format!("{} element {handle:x}: {}", if hide { "hiding" } else { "showing" }, result.message()));
        }
    }
}

/// Finds a property's index from the element's property chain. (`GetPropertyIndex` answers
/// E_INVALIDARG for every name on the taskbar's XAML.)
fn property_index(service: &IVisualTreeService2, handle: InstanceHandle, name: &str) -> Option<u32> {
    let (mut source_count, mut sources) = (0u32, core::ptr::null_mut());
    let (mut value_count, mut values) = (0u32, core::ptr::null_mut());
    unsafe {
        service
            .GetPropertyValuesChain(handle, &mut source_count, &mut sources, &mut value_count, &mut values)
            .ok()
            .ok()?;
        let found = (!values.is_null())
            .then(|| core::slice::from_raw_parts(values, value_count as usize))
            .and_then(|list| {
                list.iter().find(|v| String::from_utf16_lossy(&v.PropertyName) == name).map(|v| v.Index)
            });
        // The arrays and every string in them belong to us now.
        for list in [(sources as *mut c_void, source_count, true), (values as *mut c_void, value_count, false)] {
            if list.0.is_null() {
                continue;
            }
            if list.2 {
                core::ptr::drop_in_place(core::ptr::slice_from_raw_parts_mut(sources, list.1 as usize));
            } else {
                core::ptr::drop_in_place(core::ptr::slice_from_raw_parts_mut(values, list.1 as usize));
            }
            CoTaskMemFree(Some(list.0));
        }
        found
    }
}

/// The control window for the current thread, made if needed. XAML must be changed on the
/// element's own UI thread, so diafano.exe and the owner watcher post messages to it.
fn control_window(state: &Arc<State>, looks: &mut Looks) -> Option<usize> {
    let thread = unsafe { GetCurrentThreadId() };
    if let Some(&(_, window)) = looks.windows.iter().find(|w| w.0 == thread) {
        return Some(window);
    }
    unsafe {
        let instance = module_instance();
        static REGISTER: Once = Once::new();
        REGISTER.call_once(|| {
            let class = WNDCLASSW {
                lpfnWndProc: Some(control_proc),
                hInstance: instance,
                lpszClassName: CLASS_NAME,
                ..Default::default()
            };
            RegisterClassW(&class);
        });
        let param = Arc::into_raw(state.clone());
        match CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS_NAME,
            PCWSTR::null(),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(instance),
            Some(param as *const c_void),
        ) {
            Ok(window) => {
                looks.windows.push((thread, window.0 as usize));
                Some(window.0 as usize)
            }
            Err(e) => {
                log::write(&format!("CreateWindowExW: {e}"));
                drop(Arc::from_raw(param));
                None
            }
        }
    }
}

unsafe extern "system" fn control_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        let state = GetWindowLongPtrW(window, GWLP_USERDATA) as *const State;
        match message {
            WM_NCCREATE => {
                let create = &*(lparam.0 as *const CREATESTRUCTW);
                SetWindowLongPtrW(window, GWLP_USERDATA, create.lpCreateParams as isize);
            }
            WM_SET_LOOK if !state.is_null() => {
                let state = &*state;
                let changed = match state.looks.lock() {
                    Ok(mut looks) => looks.wanted.insert(wparam.0, lparam.0) != Some(lparam.0),
                    Err(_) => false,
                };
                if changed {
                    sync(state, window.0 as usize);
                }
                return LRESULT(0);
            }
            WM_RESTORE => {
                if !state.is_null() {
                    restore_here(&*state, window.0 as usize);
                }
                let _ = DestroyWindow(window);
                return LRESULT(0);
            }
            WM_NCDESTROY => {
                if !state.is_null() {
                    SetWindowLongPtrW(window, GWLP_USERDATA, 0);
                    drop(Arc::from_raw(state));
                }
            }
            _ => {}
        }
        DefWindowProcW(window, message, wparam, lparam)
    }
}

/// Puts back every element hidden on this window's thread.
fn restore_here(state: &State, window: usize) {
    let (mine, opacity): (Vec<Element>, Option<u32>) = match state.looks.lock() {
        Ok(mut looks) => {
            let (mine, rest) = looks.elements.drain(..).partition(|e| e.window == window);
            looks.elements = rest;
            (mine, looks.opacity)
        }
        Err(_) => return,
    };
    let Some(index) = opacity else { return };
    let hidden: Vec<_> = mine.iter().filter(|e| e.hidden).collect();
    log::write(&format!("restoring {} element(s)", hidden.len()));
    for element in hidden {
        unsafe {
            let _ = state.service.0.ClearProperty(element.handle, index);
        }
    }
}

/// Waits for diafano.exe to end, then restores the taskbar.
fn watch_owner(state: Arc<State>, owner: u32) {
    unsafe {
        if let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, owner) {
            WaitForSingleObject(process, INFINITE);
            let _ = windows::Win32::Foundation::CloseHandle(process);
        }
    }

    let windows = match state.looks.lock() {
        Ok(mut looks) => {
            looks.done = true;
            std::mem::take(&mut looks.windows)
        }
        Err(_) => return,
    };
    for (_, window) in windows {
        unsafe {
            let _ = PostMessageW(Some(HWND(window as *mut c_void)), WM_RESTORE, WPARAM(0), LPARAM(0));
        }
    }

    let callback = state.callback.lock().ok().and_then(|mut c| c.take());
    if let Some(callback) = callback {
        unsafe {
            let _ = state.service.0.UnadviseVisualTreeChange(callback.0.as_raw());
        }
    }
}

fn module_instance() -> HINSTANCE {
    let mut module = Default::default();
    unsafe {
        let _ = GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(module_instance as *const u16),
            &mut module,
        );
    }
    module.into()
}

/// Compares a caller-owned BSTR with an ASCII string.
fn wide_eq(text: *const u16, expected: &str) -> bool {
    if text.is_null() {
        return false;
    }
    unsafe {
        let len = *(text as *const u32).sub(1) as usize / 2;
        let text = core::slice::from_raw_parts(text, len);
        text.len() == expected.len() && text.iter().zip(expected.bytes()).all(|(&a, b)| a == b as u16)
    }
}
