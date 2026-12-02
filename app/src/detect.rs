//! Works out which state each taskbar is in: what is open on its monitor, and whether
//! Start, Search, Task View or battery saver is on.

use std::collections::HashMap;

use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{HMONITOR, MONITOR_DEFAULTTONEAREST, MonitorFromRect};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Shell::{AppVisibility, IAppVisibility};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowRect,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, PWSTR};

use crate::settings::{Settings, State};

/// What is going on right now, gathered once per check.
pub struct Scene {
    /// The monitor Start or Search is open on.
    start: Option<HMONITOR>,
    search: Option<HMONITOR>,
    task_view: bool,
    battery_saver: bool,
    /// Per monitor: (a window is visible on it, a window is maximised on it).
    monitors: HashMap<isize, (bool, bool)>,
}

impl Scene {
    pub fn now() -> Scene {
        let mut scene = Scene {
            start: None,
            search: None,
            task_view: false,
            battery_saver: battery_saver(),
            monitors: HashMap::new(),
        };

        let foreground = unsafe { GetForegroundWindow() };
        if !foreground.is_invalid() {
            let monitor = monitor_of(foreground);
            match process_name(foreground).as_deref() {
                Some("StartMenuExperienceHost.exe") => scene.start = Some(monitor),
                // On recent builds Start is drawn by SearchHost too, in a window also titled
                // "Search": only the launcher's visibility tells them apart.
                Some("SearchHost.exe") | Some("SearchApp.exe") => {
                    if launcher_visible() {
                        scene.start = Some(monitor);
                    } else {
                        scene.search = Some(monitor);
                    }
                }
                _ => {}
            }
            if class_name(foreground) == "XamlExplorerHostIslandWindow"
                && window_text(foreground) == "Task View"
            {
                scene.task_view = true;
            }
        }

        unsafe extern "system" fn each(window: HWND, scene: LPARAM) -> BOOL {
            let scene = unsafe { &mut *(scene.0 as *mut Scene) };
            if counts(window) {
                let monitor = monitor_of(window);
                let entry = scene.monitors.entry(monitor.0 as isize).or_default();
                entry.0 = true;
                entry.1 |= unsafe { IsZoomed(window) }.as_bool();
            }
            BOOL(1)
        }
        unsafe {
            let _ = EnumWindows(Some(each), LPARAM(&mut scene as *mut _ as isize));
        }
        scene
    }

    /// The state that decides a taskbar's look, skipping states that are turned off.
    /// The order follows TranslucentTB's.
    pub fn state_for(&self, taskbar: HWND, settings: &Settings) -> State {
        let monitor = monitor_of(taskbar);
        let (visible, maximised) = self
            .monitors
            .get(&(monitor.0 as isize))
            .copied()
            .unwrap_or_default();
        let candidates = [
            (State::StartOpened, self.start == Some(monitor)),
            (State::SearchOpened, self.search == Some(monitor)),
            (State::TaskViewOpened, self.task_view),
            (State::BatterySaver, self.battery_saver),
            (State::MaximisedWindow, maximised),
            (State::VisibleWindow, visible),
        ];
        candidates
            .into_iter()
            .find(|&(state, active)| active && settings.get(state).enabled)
            .map_or(State::Desktop, |(state, _)| state)
    }
}

/// Whether a top-level window counts as "a window on the desktop": shown, not minimised, not
/// hidden by DWM (as other virtual desktops' windows are), not a tool window or part of the
/// shell, and not empty.
fn counts(window: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool() {
            return false;
        }
        let ex_style = GetWindowLongW(window, GWL_EXSTYLE) as u32;
        if ex_style & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 {
            return false;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED,
            &mut cloaked as *mut _ as *mut _,
            size_of::<u32>() as u32,
        );
        if cloaked != 0 {
            return false;
        }
        let mut rect = RECT::default();
        if GetWindowRect(window, &mut rect).is_err() || rect.right <= rect.left || rect.bottom <= rect.top {
            return false;
        }
    }
    !matches!(
        class_name(window).as_str(),
        "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Progman" | "WorkerW" | "Diafano"
    )
}

/// The monitor a window is mostly on, from its rectangle. (`MonitorFromWindow` gave
/// different answers for Search's window and the taskbar under it.)
fn monitor_of(window: HWND) -> HMONITOR {
    let mut rect = RECT::default();
    unsafe {
        let _ = GetWindowRect(window, &mut rect);
        MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST)
    }
}

/// Whether Start is open, as `IAppVisibility` reports it.
fn launcher_visible() -> bool {
    thread_local! {
        static VISIBILITY: Option<IAppVisibility> =
            unsafe { CoCreateInstance(&AppVisibility, None, CLSCTX_INPROC_SERVER).ok() };
    }
    VISIBILITY.with(|v| {
        v.as_ref()
            .is_some_and(|v| unsafe { v.IsLauncherVisible() }.is_ok_and(|b| b.as_bool()))
    })
}

fn battery_saver() -> bool {
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut status).is_ok() && status.SystemStatusFlag == 1 }
}

fn class_name(window: HWND) -> String {
    let mut buffer = [0u16; 64];
    let len = unsafe { GetClassNameW(window, &mut buffer) } as usize;
    String::from_utf16_lossy(&buffer[..len])
}

fn window_text(window: HWND) -> String {
    let mut buffer = [0u16; 64];
    let len = unsafe { GetWindowTextW(window, &mut buffer) } as usize;
    String::from_utf16_lossy(&buffer[..len])
}

/// The file name of the process that owns a window, such as `SearchHost.exe`.
fn process_name(window: HWND) -> Option<String> {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(window, Some(&mut pid));
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 260];
        let mut len = buffer.len() as u32;
        let ok =
            QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut len);
        let _ = windows::Win32::Foundation::CloseHandle(process);
        ok.ok()?;
        let path = String::from_utf16_lossy(&buffer[..len as usize]);
        Some(path.rsplit('\\').next().unwrap_or_default().to_string())
    }
}
