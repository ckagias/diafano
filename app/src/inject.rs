//! Loads the tap (diafano_tap.dll) into explorer.exe through XAML diagnostics.

use std::path::PathBuf;

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_NOT_FOUND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetWindowThreadProcessId, HWND_MESSAGE, PostMessageW, WM_APP,
};
use windows::core::{GUID, HRESULT, HSTRING, PCWSTR, s, w};

/// Must match `CLSID_TAP` in the tap.
const CLSID_TAP: GUID = GUID::from_u128(0x0706b608_1ca5_4cff_aa96_142cb2e8d0c5);

type InitializeXamlDiagnosticsEx =
    unsafe extern "system" fn(PCWSTR, u32, PCWSTR, PCWSTR, GUID, PCWSTR) -> HRESULT;

pub fn explorer_pid() -> Option<u32> {
    unsafe {
        let tray = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).ok()?;
        let mut pid = 0;
        GetWindowThreadProcessId(tray, Some(&mut pid));
        (pid != 0).then_some(pid)
    }
}

/// Injects the tap into the explorer.exe that owns the taskbar. Blocks for up to ~30 s while
/// the taskbar is still starting up, so call it off the UI thread.
pub fn inject() -> Result<(), String> {
    // A tap already in this explorer (from an earlier run) is taken over, not loaded again:
    // a second XAML diagnostics connection can crash explorer.
    if let Some(pid) = explorer_pid()
        && take_over(pid)
    {
        return Ok(());
    }
    let dll = prepare_dll()?;
    let dll = HSTRING::from(dll.as_os_str());
    let owner = HSTRING::from(unsafe { GetCurrentProcessId() }.to_string());

    let initialize: InitializeXamlDiagnosticsEx = unsafe {
        let xaml = LoadLibraryExW(w!("Windows.UI.Xaml.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
            .map_err(|e| format!("Windows.UI.Xaml.dll: {e}"))?;
        let proc = GetProcAddress(xaml, s!("InitializeXamlDiagnosticsEx"))
            .ok_or("InitializeXamlDiagnosticsEx is missing")?;
        core::mem::transmute(proc)
    };

    // HRESULT_FROM_WIN32 (FACILITY_WIN32 is 7).
    let not_found = HRESULT::from_components(1, 7, ERROR_NOT_FOUND.0);
    let already_exists = HRESULT::from_components(1, 7, ERROR_ALREADY_EXISTS.0);
    let mut attempts = 0;
    let mut connection = 1;
    loop {
        let pid = explorer_pid().ok_or("the taskbar is not running")?;
        let endpoint = HSTRING::from(format!("VisualDiagConnection{connection}"));
        let result = unsafe {
            initialize(
                PCWSTR(endpoint.as_ptr()),
                pid,
                PCWSTR::null(),
                PCWSTR(dll.as_ptr()),
                CLSID_TAP,
                PCWSTR(owner.as_ptr()),
            )
        };
        if result.is_ok() {
            return Ok(());
        }
        if result == already_exists && connection < 100 {
            connection += 1;
        } else if result == not_found && attempts < 60 {
            // The taskbar's XAML is not up yet (explorer just started).
            attempts += 1;
            std::thread::sleep(std::time::Duration::from_millis(500));
        } else {
            return Err(format!(
                "InitializeXamlDiagnosticsEx failed: {}",
                result.message()
            ));
        }
    }
}

/// Must match the tap.
const WM_HELLO: u32 = WM_APP + 4;

/// Tells a tap already running in explorer `pid` that this process is its owner now.
fn take_over(pid: u32) -> bool {
    unsafe {
        let mut after = None;
        while let Ok(window) = FindWindowExW(Some(HWND_MESSAGE), after, w!("DiafanoTap2"), PCWSTR::null()) {
            let mut owner = 0;
            GetWindowThreadProcessId(window, Some(&mut owner));
            if owner == pid {
                let me = GetCurrentProcessId() as usize;
                return PostMessageW(Some(window), WM_HELLO, WPARAM(me), LPARAM(0)).is_ok();
            }
            after = Some(window);
        }
    }
    false
}

/// Copies the tap next to the exe into `%LOCALAPPDATA%\Diafano`, named after its contents.
/// Explorer keeps a loaded DLL locked until it restarts, so loading a copy means a new build
/// (or update) of Diafano never collides with the one explorer still holds.
fn prepare_dll() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let source = exe.with_file_name("diafano_tap.dll");
    let bytes = std::fs::read(&source).map_err(|e| format!("{}: {e}", source.display()))?;

    let dir =
        PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set")?).join("Diafano");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name = format!("diafano_tap_{:016x}.dll", fnv1a(&bytes));
    let target = dir.join(&name);
    if !target.exists() {
        std::fs::write(&target, &bytes).map_err(|e| format!("{}: {e}", target.display()))?;
    }

    // Old copies that explorer no longer holds can go. Locked ones fail to delete, which is fine.
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let file = entry.file_name();
            let file = file.to_string_lossy();
            if file.starts_with("diafano_tap_") && file.ends_with(".dll") && file != name {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    Ok(target)
}

fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |hash, &b| {
        (hash ^ b as u64).wrapping_mul(0x100000001b3)
    })
}
