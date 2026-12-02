//! Sets the taskbar windows' accent with the undocumented `SetWindowCompositionAttribute`.
//! On Windows 11 this only shows once the taskbar's XAML background is hidden (see the tap).

use core::ffi::c_void;
use std::sync::OnceLock;

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetClassNameW};
use windows::core::{BOOL, s, w};

use crate::settings::{Look, Settings};

const WCA_ACCENT_POLICY: u32 = 19;

const ACCENT_DISABLED: u32 = 0;
const ACCENT_ENABLE_TRANSPARENTGRADIENT: u32 = 2;
const ACCENT_ENABLE_BLURBEHIND: u32 = 3;
const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;

/// Tells the accent to use `color`.
const FLAG_USE_COLOR: u32 = 2;

#[repr(C)]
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
        Some(core::mem::transmute::<_, SetWindowCompositionAttribute>(proc))
    })
}

/// Applies the chosen look to every taskbar.
pub fn apply(settings: &Settings) {
    let state = match settings.look {
        Look::Clear => ACCENT_ENABLE_TRANSPARENTGRADIENT,
        Look::Blur => ACCENT_ENABLE_BLURBEHIND,
        Look::Acrylic => ACCENT_ENABLE_ACRYLICBLURBEHIND,
    };
    set_all(AccentPolicy { state, flags: FLAG_USE_COLOR, color: settings.gradient_color(), animation: 0 });
}

/// Puts the accent back to what Windows uses.
pub fn reset() {
    set_all(AccentPolicy { state: ACCENT_DISABLED, flags: 0, color: 0, animation: 0 });
}

fn set_all(mut policy: AccentPolicy) {
    let Some(set) = api() else { return };
    for window in taskbars() {
        let mut data = CompositionData {
            attribute: WCA_ACCENT_POLICY,
            data: &mut policy as *mut _ as *mut c_void,
            size: size_of::<AccentPolicy>(),
        };
        unsafe {
            let _ = set(window, &mut data);
        }
    }
}

/// The main taskbar and the ones on other monitors.
pub fn taskbars() -> Vec<HWND> {
    unsafe extern "system" fn each(window: HWND, list: LPARAM) -> BOOL {
        let mut class = [0u16; 32];
        let len = unsafe { GetClassNameW(window, &mut class) } as usize;
        let class = String::from_utf16_lossy(&class[..len]);
        if class == "Shell_TrayWnd" || class == "Shell_SecondaryTrayWnd" {
            unsafe { (*(list.0 as *mut Vec<HWND>)).push(window) };
        }
        BOOL(1)
    }
    let mut list = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut list as *mut _ as isize));
    }
    list
}
