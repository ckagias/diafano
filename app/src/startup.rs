//! "Open at boot": a value under the user's `Run` key that starts Diafano at sign-in. Task
//! Manager lists it under Startup apps, with the name and icon embedded in diafano.exe.

use std::path::Path;

use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RRF_RT_REG_SZ, RegCloseKey, RegDeleteValueW,
    RegGetValueW, RegOpenKeyExW, RegSetValueExW,
};
use windows::core::{PCWSTR, w};

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: PCWSTR = w!("Diafano");

/// Whether Diafano is set to start at sign-in, from where this copy is.
pub fn enabled() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    read().is_some_and(|command| command.eq_ignore_ascii_case(&command_for(&exe)))
}

/// Whether any copy of Diafano is set to start at sign-in.
pub fn is_set() -> bool {
    read().is_some()
}

/// Turns opening at boot on or off for this copy.
pub fn set(on: bool) -> Result<(), String> {
    if on {
        set_to(&std::env::current_exe().map_err(|e| e.to_string())?)
    } else {
        remove()
    }
}

pub fn set_to(exe: &Path) -> Result<(), String> {
    let wide: Vec<u16> = command_for(exe).encode_utf16().chain([0]).collect();
    let bytes = unsafe { core::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2) };
    with_key(|key| unsafe { RegSetValueExW(key, NAME, None, REG_SZ, Some(bytes)) }.ok())
}

pub fn remove() -> Result<(), String> {
    with_key(|key| unsafe { RegDeleteValueW(key, NAME) }.ok())
}

fn with_key(f: impl FnOnce(HKEY) -> windows::core::Result<()>) -> Result<(), String> {
    unsafe {
        let mut key = HKEY::default();
        RegOpenKeyExW(HKEY_CURRENT_USER, RUN, None, KEY_SET_VALUE, &mut key)
            .ok()
            .map_err(|e| e.to_string())?;
        let result = f(key);
        let _ = RegCloseKey(key);
        result.map_err(|e| e.to_string())
    }
}

fn read() -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut size = (buffer.len() * 2) as u32;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
        .ok()
        .ok()?;
    }
    let len = (size as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buffer[..len]))
}

fn command_for(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}
