//! Sets each taskbar's look: its window accent, through the undocumented
//! `SetWindowCompositionAttribute`, and its XAML background and line, through the tap.
//! On Windows 11 the accent only shows once the XAML background is hidden.

use core::ffi::c_void;
use std::sync::OnceLock;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetClassNameW, HWND_MESSAGE, PostMessageW, WM_APP,
};
use windows::core::{BOOL, PCWSTR, s, w};

use crate::settings::{Accent, Appearance};

const WCA_ACCENT_POLICY: u32 = 19;

const ACCENT_DISABLED: u32 = 0;
const ACCENT_ENABLE_GRADIENT: u32 = 1;
const ACCENT_ENABLE_TRANSPARENTGRADIENT: u32 = 2;

/// Tells the accent to use `color`.
const FLAG_USE_COLOR: u32 = 2;

#[repr(C)]
#[derive(Clone, Copy)]
struct AccentPolicy {
    state: u32,
    flags: u32,
    color: u32,
    animation: u32,
}

#[repr(C)]
struct CompositionData {
    attribute: u32,
    data: *mut c_void,
    size: usize,
}

type SetWindowCompositionAttribute = unsafe extern "system" fn(HWND, *mut CompositionData) -> BOOL;

fn api() -> Option<SetWindowCompositionAttribute> {
    static API: OnceLock<Option<SetWindowCompositionAttribute>> = OnceLock::new();
    *API.get_or_init(|| unsafe {
        let user32 = GetModuleHandleW(w!("user32.dll")).ok()?;
        let proc = GetProcAddress(user32, s!("SetWindowCompositionAttribute"))?;
        Some(core::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            SetWindowCompositionAttribute,
        >(proc))
    })
}

/// Gives one taskbar an appearance: the window's accent here, and the XAML background and
/// line through the tap in explorer.exe.
pub fn apply(taskbar: HWND, appearance: &Appearance) {
    let (state, show) = match appearance.accent {
        Accent::Normal => (ACCENT_DISABLED, SHOW_FILL | SHOW_LINE),
        Accent::Opaque => (
            ACCENT_ENABLE_GRADIENT,
            if appearance.line { SHOW_LINE } else { 0 },
        ),
        Accent::Clear => (
            ACCENT_ENABLE_TRANSPARENTGRADIENT,
            if appearance.line { SHOW_LINE } else { 0 },
        ),
    };
    let color = if state == ACCENT_DISABLED {
        0
    } else {
        appearance.gradient_color()
    };
    let flags = if state == ACCENT_DISABLED {
        0
    } else {
        FLAG_USE_COLOR
    };
    set_accent(
        taskbar,
        &AccentPolicy {
            state,
            flags,
            color,
            animation: 0,
        },
    );
    tell_tap(taskbar, show);
}

/// Puts the accent back to what Windows uses. (The tap restores the XAML on its own when
/// Diafano exits.)
pub fn reset() {
    let policy = AccentPolicy {
        state: ACCENT_DISABLED,
        flags: 0,
        color: 0,
        animation: 0,
    };
    for window in taskbars() {
        set_accent(window, &policy);
    }
}

/// Must match the tap.
const WM_SET_LOOK: u32 = WM_APP + 2;
const SHOW_FILL: isize = 1;
const SHOW_LINE: isize = 2;

/// Posts the wanted background and line to the tap's control window on each explorer UI
/// thread. Each one changes only the taskbars it holds, and ignores a repeat.
fn tell_tap(taskbar: HWND, show: isize) {
    unsafe {
        let mut after = None;
        while let Ok(window) = FindWindowExW(Some(HWND_MESSAGE), after, w!("DiafanoTap2"), PCWSTR::null()) {
            let _ = PostMessageW(
                Some(window),
                WM_SET_LOOK,
                WPARAM(taskbar.0 as usize),
                LPARAM(show),
            );
            // Taskbars the tap could not match to a window follow the main one.
            if is_main(taskbar) {
                let _ = PostMessageW(Some(window), WM_SET_LOOK, WPARAM(0), LPARAM(show));
            }
            after = Some(window);
        }
    }
}

fn is_main(taskbar: HWND) -> bool {
    let mut class = [0u16; 32];
    let len = unsafe { GetClassNameW(taskbar, &mut class) } as usize;
    String::from_utf16_lossy(&class[..len]) == "Shell_TrayWnd"
}

fn set_accent(window: HWND, policy: &AccentPolicy) {
    let Some(set) = api() else { return };
    let mut policy = *policy;
    let mut data = CompositionData {
        attribute: WCA_ACCENT_POLICY,
        data: &mut policy as *mut _ as *mut c_void,
        size: size_of::<AccentPolicy>(),
    };
    unsafe {
        let _ = set(window, &mut data);
    }
}

/// The main taskbar and the ones on other monitors. Found by class rather than with
/// `EnumWindows`, which skips the main taskbar while Start or Search is open.
pub fn taskbars() -> Vec<HWND> {
    let mut list = Vec::new();
    unsafe {
        if let Ok(main) = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) {
            list.push(main);
        }
        let mut after = None;
        while let Ok(window) = FindWindowExW(None, after, w!("Shell_SecondaryTrayWnd"), PCWSTR::null()) {
            list.push(window);
            after = Some(window);
        }
    }
    list
}
