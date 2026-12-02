//! `diafano.exe --install` and `--uninstall`: a per-user install, with no admin rights.
//!
//! Installing copies diafano.exe and diafano_tap.dll to `%LOCALAPPDATA%\Programs\Diafano`,
//! adds a Start menu shortcut (so Windows search finds it) and an entry in Settings > Apps,
//! then starts the installed copy. Uninstalling removes all of that, and Diafano's settings.

use std::path::{Path, PathBuf};
use std::process::Command;

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IPersistFile,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW,
};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetWindowThreadProcessId, MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MessageBoxW,
    PostMessageW, WM_CLOSE,
};
use windows::core::{HSTRING, Interface, PCWSTR, w};

use crate::startup;

const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Diafano";

pub fn install() {
    match try_install() {
        Ok(exe) => {
            let _ = Command::new(&exe).spawn();
            message(
                "Diafano is installed. Find it in Start, and its icon in the tray.\n\n\
                 To remove it, use Settings > Apps > Installed apps.",
                false,
            );
        }
        Err(problem) => message(&format!("Diafano could not be installed.\n\n{problem}"), true),
    }
}

pub fn uninstall() {
    match try_uninstall() {
        Ok(()) => message("Diafano is uninstalled.", false),
        Err(problem) => message(
            &format!("Diafano could not be fully uninstalled.\n\n{problem}"),
            true,
        ),
    }
}

fn try_install() -> Result<PathBuf, String> {
    let source = std::env::current_exe().map_err(|e| e.to_string())?;
    let source_dir = source.parent().ok_or("cannot find this program's folder")?;
    let dll = source_dir.join("diafano_tap.dll");
    if !dll.exists() {
        return Err(format!("{} is missing.", dll.display()));
    }

    let dir = install_dir()?;
    let exe = dir.join("diafano.exe");
    close_running();
    if !same_path(source_dir, &dir) {
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        std::fs::copy(&source, &exe).map_err(|e| format!("{}: {e}", exe.display()))?;
        let target = dir.join("diafano_tap.dll");
        std::fs::copy(&dll, &target).map_err(|e| format!("{}: {e}", target.display()))?;
    }

    create_shortcut(&exe, &shortcut_path()?)?;
    register_uninstall(&exe, &dir)?;
    // A copy that was set to open at boot from somewhere else now opens the installed one.
    if startup::is_set() {
        startup::set_to(&exe)?;
    }
    Ok(exe)
}

fn try_uninstall() -> Result<(), String> {
    close_running();
    let _ = startup::remove();
    if let Ok(shortcut) = shortcut_path() {
        let _ = std::fs::remove_file(shortcut);
    }
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(UNINSTALL_KEY));
    }
    // Settings and logs. The tap copies explorer still holds stay until it restarts.
    for var in ["APPDATA", "LOCALAPPDATA"] {
        if let Some(base) = std::env::var_os(var) {
            let _ = std::fs::remove_dir_all(PathBuf::from(base).join("Diafano"));
        }
    }

    let dir = install_dir()?;
    if dir.exists() {
        // This program may be running from there, so the folder goes once it has exited.
        let script = format!("timeout /t 2 /nobreak >nul & rmdir /s /q \"{}\"", dir.display());
        use std::os::windows::process::CommandExt;
        Command::new("cmd")
            .args(["/c", &script])
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn install_dir() -> Result<PathBuf, String> {
    let base = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set")?;
    Ok(PathBuf::from(base).join("Programs").join("Diafano"))
}

fn shortcut_path() -> Result<PathBuf, String> {
    let base = std::env::var_os("APPDATA").ok_or("APPDATA is not set")?;
    Ok(PathBuf::from(base).join(r"Microsoft\Windows\Start Menu\Programs\Diafano.lnk"))
}

fn same_path(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Asks a running Diafano to quit (it restores the taskbar) and waits for it to go.
fn close_running() {
    unsafe {
        let Ok(window) = FindWindowW(w!("Diafano"), w!("Diafano")) else {
            return;
        };
        let mut pid = 0;
        GetWindowThreadProcessId(window, Some(&mut pid));
        let process = OpenProcess(PROCESS_SYNCHRONIZE, false, pid);
        let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
        if let Ok(process) = process {
            WaitForSingleObject(process, 5000);
            let _ = windows::Win32::Foundation::CloseHandle(process);
        }
    }
}

fn create_shortcut(exe: &Path, shortcut: &Path) -> Result<(), String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
        let exe_text = HSTRING::from(exe.as_os_str());
        link.SetPath(&exe_text).map_err(|e| e.to_string())?;
        if let Some(dir) = exe.parent() {
            link.SetWorkingDirectory(&HSTRING::from(dir.as_os_str()))
                .map_err(|e| e.to_string())?;
        }
        link.SetDescription(w!("A clear, tinted taskbar"))
            .map_err(|e| e.to_string())?;
        let file: IPersistFile = link.cast().map_err(|e| e.to_string())?;
        file.Save(&HSTRING::from(shortcut.as_os_str()), true)
            .map_err(|e| e.to_string())
    }
}

fn register_uninstall(exe: &Path, dir: &Path) -> Result<(), String> {
    let exe_text = exe.display().to_string();
    let size_kb = [exe.to_path_buf(), dir.join("diafano_tap.dll")]
        .iter()
        .filter_map(|p| std::fs::metadata(p).ok())
        .map(|m| m.len())
        .sum::<u64>()
        .div_ceil(1024) as u32;
    unsafe {
        let mut key = HKEY::default();
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(UNINSTALL_KEY),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut key,
            None,
        )
        .ok()
        .map_err(|e| e.to_string())?;
        let strings = [
            ("DisplayName", "Diafano".to_string()),
            ("DisplayVersion", env!("CARGO_PKG_VERSION").to_string()),
            ("Publisher", "Diafano".to_string()),
            ("DisplayIcon", format!("{exe_text},0")),
            ("InstallLocation", dir.display().to_string()),
            ("UninstallString", format!("\"{exe_text}\" --uninstall")),
        ];
        for (name, value) in strings {
            let wide: Vec<u16> = value.encode_utf16().chain([0]).collect();
            let bytes = core::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
            let _ = RegSetValueExW(key, &HSTRING::from(name), None, REG_SZ, Some(bytes));
        }
        for (name, value) in [("NoModify", 1u32), ("NoRepair", 1), ("EstimatedSize", size_kb)] {
            let _ = RegSetValueExW(
                key,
                &HSTRING::from(name),
                None,
                REG_DWORD,
                Some(&value.to_le_bytes()),
            );
        }
        let _ = RegCloseKey(key);
    }
    Ok(())
}

fn message(text: &str, error: bool) {
    let icon = if error { MB_ICONERROR } else { MB_ICONINFORMATION };
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), w!("Diafano"), MB_OK | icon);
    }
}
