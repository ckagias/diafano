//! Diafano's taskbar helper. `InitializeXamlDiagnosticsEx` loads this DLL into explorer.exe.
//!
//! It watches the taskbar's XAML tree and sets the opacity of the `BackgroundFill` and
//! `BackgroundStroke` rectangles inside `Taskbar.TaskbarFrame` to 0, so the window's accent
//! (clear, blur or acrylic, set by diafano.exe) shows through. When the diafano.exe process
//! that injected it ends, for any reason (quit, crash, killed), it puts the background back.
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
    CREATESTRUCTW, CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA,
    GetWindowLongPtrW, HWND_MESSAGE, PostMessageW, RegisterClassW, SetWindowLongPtrW, WM_APP,
    WM_NCCREATE, WM_NCDESTROY, WNDCLASSW, WINDOW_EX_STYLE, WINDOW_STYLE,
};
use windows_core::{BOOL, BSTR, GUID, HRESULT, IUnknown, Interface, PCWSTR, Ref, implement, w};

use xaml::*;

/// Must match `CLSID_TAP` in the app.
pub const CLSID_TAP: GUID = GUID::from_u128(0x0706b608_1ca5_4cff_aa96_142cb2e8d0c5);

const WM_RESTORE: u32 = WM_APP + 1;
const CLASS_NAME: PCWSTR = w!("DiafanoTapRestore");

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
            callback: Mutex::new(None),
            tree: Mutex::new(Tree { nodes: HashMap::new(), candidates: Vec::new() }),
            hidden: Mutex::new(Hidden { done: false, elements: Vec::new(), windows: Vec::new() }),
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
    callback: Mutex<Option<Shared<IVisualTreeServiceCallback2>>>,
    tree: Mutex<Tree>,
    hidden: Mutex<Hidden>,
}

/// The elements seen so far. The tree does not arrive top-down: an element can be reported
/// before the elements above it are linked in, so background rectangles wait as candidates
/// until their ancestry is known.
struct Tree {
    /// element -> (parent, is a `Taskbar.TaskbarFrame`)
    nodes: HashMap<InstanceHandle, (InstanceHandle, bool)>,
    /// `BackgroundFill` / `BackgroundStroke` rectangles not yet known to be in a taskbar frame.
    candidates: Vec<InstanceHandle>,
}

enum Ancestry {
    InFrame,
    NotInFrame,
    Unknown,
}

impl Tree {
    fn ancestry(&self, mut handle: InstanceHandle) -> Ancestry {
        // A depth limit guards against a cycle from reused handles.
        for _ in 0..64 {
            match self.nodes.get(&handle) {
                Some(&(_, true)) => return Ancestry::InFrame,
                Some(&(0, false)) => return Ancestry::NotInFrame,
                Some(&(parent, false)) => handle = parent,
                None => return Ancestry::Unknown,
            }
        }
        Ancestry::NotInFrame
    }

    /// Takes the candidates now known to be inside a taskbar frame.
    fn take_ready(&mut self) -> Vec<InstanceHandle> {
        let mut ready = Vec::new();
        let candidates = std::mem::take(&mut self.candidates);
        for handle in candidates {
            match self.ancestry(handle) {
                Ancestry::InFrame => ready.push(handle),
                Ancestry::NotInFrame => {}
                Ancestry::Unknown => self.candidates.push(handle),
            }
        }
        ready
    }
}

struct Hidden {
    /// Set once the owner process has ended: nothing new gets hidden after that.
    done: bool,
    /// (element, Opacity property index, the restore window on the element's UI thread)
    elements: Vec<(InstanceHandle, u32, usize)>,
    /// One restore window per UI thread: (thread id, window).
    windows: Vec<(u32, usize)>,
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
                tree.candidates.retain(|&c| c != element.Handle);
            }
            if let Ok(mut hidden) = state.hidden.lock() {
                hidden.elements.retain(|e| e.0 != element.Handle);
            }
            return S_OK;
        }
        if mutation != MUTATION_ADD {
            return S_OK;
        }

        let ready = {
            let Ok(mut tree) = state.tree.lock() else { return S_OK };
            let is_frame = wide_eq(element.Type, "Taskbar.TaskbarFrame");
            tree.nodes.insert(element.Handle, (relation.Parent, is_frame));
            if wide_eq(element.Type, "Windows.UI.Xaml.Shapes.Rectangle")
                && (wide_eq(element.Name, "BackgroundFill") || wide_eq(element.Name, "BackgroundStroke"))
            {
                tree.candidates.push(element.Handle);
            }
            if tree.candidates.is_empty() { Vec::new() } else { tree.take_ready() }
        };
        for handle in ready {
            hide(state, handle);
        }
        S_OK
    }
}

impl IVisualTreeServiceCallback2_Impl for Watcher_Impl {
    unsafe fn OnElementStateChanged(&self, _: InstanceHandle, _: i32, _: PCWSTR) -> HRESULT {
        S_OK
    }
}

/// Runs on the element's UI thread. No lock is held across the XAML calls, since XAML may call
/// back into `OnVisualTreeChange` on this same thread while they run.
fn hide(state: &Arc<State>, handle: InstanceHandle) {
    let window = {
        let Ok(mut hidden) = state.hidden.lock() else { return };
        if hidden.done || hidden.elements.iter().any(|e| e.0 == handle) {
            return;
        }
        let Some(window) = restore_window(state, &mut hidden) else {
            log::write("could not make the restore window");
            return;
        };
        window
    };

    let service = &state.service.0;
    let Some(index) = property_index(service, handle, "Opacity") else {
        log::write("no Opacity property");
        return;
    };
    unsafe {
        let type_name = BSTR::from("Windows.Foundation.Double");
        let zero = BSTR::from("0");
        let mut value = 0;
        let created = service.CreateInstance(type_name.as_ptr(), zero.as_ptr(), &mut value);
        let set = if created.is_ok() { service.SetProperty(handle, value, index) } else { created };
        log::write(&format!("hiding element {handle:x}: {}", set.message()));
        if set.is_err() {
            return;
        }
    }

    let undo = match state.hidden.lock() {
        Ok(mut hidden) if !hidden.done => {
            hidden.elements.push((handle, index, window));
            false
        }
        _ => true,
    };
    // diafano.exe ended while this was being hidden.
    if undo {
        unsafe {
            let _ = service.ClearProperty(handle, index);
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

/// The restore window for the current thread, made if needed. Restoring has to happen on the
/// element's own UI thread, so the owner watcher posts a message to this window.
fn restore_window(state: &Arc<State>, hidden: &mut Hidden) -> Option<usize> {
    let thread = unsafe { GetCurrentThreadId() };
    if let Some(&(_, window)) = hidden.windows.iter().find(|w| w.0 == thread) {
        return Some(window);
    }
    unsafe {
        let instance = module_instance();
        static REGISTER: Once = Once::new();
        REGISTER.call_once(|| {
            let class = WNDCLASSW {
                lpfnWndProc: Some(restore_proc),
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
                hidden.windows.push((thread, window.0 as usize));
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

unsafe extern "system" fn restore_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match message {
            WM_NCCREATE => {
                let create = &*(lparam.0 as *const CREATESTRUCTW);
                SetWindowLongPtrW(window, GWLP_USERDATA, create.lpCreateParams as isize);
            }
            WM_RESTORE => {
                let state = GetWindowLongPtrW(window, GWLP_USERDATA) as *const State;
                if !state.is_null() {
                    restore_here(&*state, window.0 as usize);
                }
                let _ = DestroyWindow(window);
                return LRESULT(0);
            }
            WM_NCDESTROY => {
                let state = GetWindowLongPtrW(window, GWLP_USERDATA) as *const State;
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
    let mine: Vec<_> = match state.hidden.lock() {
        Ok(mut hidden) => {
            let (mine, rest) = hidden.elements.drain(..).partition(|e| e.2 == window);
            hidden.elements = rest;
            mine
        }
        Err(_) => return,
    };
    log::write(&format!("restoring {} element(s)", mine.len()));
    for (handle, index, _) in mine {
        unsafe {
            let _ = state.service.0.ClearProperty(handle, index);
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

    let windows = match state.hidden.lock() {
        Ok(mut hidden) => {
            hidden.done = true;
            std::mem::take(&mut hidden.windows)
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
