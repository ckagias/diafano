//! Diafano: a clear, blurred or acrylic Windows taskbar, from a tray icon.

#![windows_subsystem = "windows"]

mod accent;
mod icon;
mod inject;
mod log;
mod settings;

use std::cell::RefCell;

use windows::Win32::Foundation::{
    COLORREF, ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::Controls::Dialogs::{
    CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW, ChooseColorW,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, EVENT_SYSTEM_FOREGROUND, GetCursorPos, GetMessageW, HICON,
    LoadIconW, IDI_APPLICATION, MF_CHECKED, MF_POPUP, MF_SEPARATOR, MF_STRING, MSG,
    PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SetForegroundWindow,
    SetTimer, TPM_BOTTOMALIGN, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage,
    WINEVENT_OUTOFCONTEXT, WINDOW_EX_STYLE, WM_APP, WM_COMMAND, WM_CONTEXTMENU, WM_DESTROY,
    WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_OVERLAPPED,
};
use windows::core::{PCWSTR, w};

use settings::{Look, Settings};

const WM_TRAY: u32 = WM_APP + 1;
/// Posted by the injection thread: lparam is a boxed error message, or 0 on success.
const WM_INJECTED: u32 = WM_APP + 2;

const ID_LOOK: usize = 100; // + index into Look::ALL
const ID_TINT: usize = 200;
const ID_STRENGTH: usize = 300; // + a value from STRENGTHS
const ID_QUIT: usize = 900;

const STRENGTHS: [u8; 5] = [0, 25, 50, 75, 100];

/// Explorer sometimes puts its own accent back; this is how often Diafano re-applies its own.
const REAPPLY_MS: u32 = 1000;

struct App {
    window: HWND,
    icon: HICON,
    settings: Settings,
    taskbar_created: u32,
    /// Why the taskbar could not be reached, if it could not.
    problem: Option<String>,
    custom_colors: [COLORREF; 16],
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|app| app.try_borrow_mut().ok()?.as_mut().map(f))
}

fn main() {
    unsafe {
        let _instance_lock = CreateMutexW(None, true, w!("Local\\Diafano"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }

        let module = GetModuleHandleW(None).unwrap_or_default();
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: module.into(),
            lpszClassName: w!("Diafano"),
            ..Default::default()
        };
        RegisterClassW(&class);
        // A real (hidden) top-level window, so it gets the TaskbarCreated broadcast.
        let Ok(window) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("Diafano"),
            w!("Diafano"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(module.into()),
            None,
        ) else {
            return;
        };

        let icon = icon::create()
            .or_else(|| LoadIconW(None, IDI_APPLICATION).ok())
            .unwrap_or_default();
        APP.with(|app| {
            *app.borrow_mut() = Some(App {
                window,
                icon,
                settings: Settings::load(),
                taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
                problem: None,
                custom_colors: [COLORREF(0x00ffffff); 16],
            })
        });

        with_app(|app| tray(app, NIM_ADD));
        start_injection(window);
        reapply();
        SetTimer(Some(window), 1, REAPPLY_MS, None);
        let _hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(on_foreground),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );

        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }

        accent::reset();
        with_app(|app| tray(app, NIM_DELETE));
        // The tap in explorer.exe sees this process end and puts the taskbar's XAML back.
    }
}

fn reapply() {
    with_app(|app| accent::apply(&app.settings));
}

unsafe extern "system" fn on_foreground(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    reapply();
}

fn start_injection(window: HWND) {
    let window = window.0 as usize;
    std::thread::spawn(move || {
        // On failure the message carries the reason, which the window procedure takes back.
        let result = inject::inject();
        log::write(&format!("injection: {result:?}"));
        let problem = match result {
            Ok(()) => 0,
            Err(problem) => Box::into_raw(Box::new(problem)) as isize,
        };
        unsafe {
            let _ = PostMessageW(Some(HWND(window as _)), WM_INJECTED, WPARAM(0), LPARAM(problem));
        }
    });
}

fn tray(app: &App, action: windows::Win32::UI::Shell::NOTIFY_ICON_MESSAGE) {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: app.window,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: app.icon,
        ..Default::default()
    };
    let tip = match &app.problem {
        Some(problem) => format!("Diafano: {problem}"),
        None => format!("Diafano: {}", app.settings.look.label()),
    };
    let tip: Vec<u16> = tip.encode_utf16().take(data.szTip.len() - 1).collect();
    data.szTip[..tip.len()].copy_from_slice(&tip);
    unsafe {
        let _ = Shell_NotifyIconW(action, &data);
    }
}

fn show_menu(window: HWND) {
    let Some(settings) = with_app(|app| app.settings) else { return };
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        for (i, look) in Look::ALL.iter().enumerate() {
            let checked = if *look == settings.look { MF_CHECKED } else { MF_STRING };
            let label: Vec<u16> = look.label().encode_utf16().chain([0]).collect();
            let _ = AppendMenuW(menu, MF_STRING | checked, ID_LOOK + i, PCWSTR(label.as_ptr()));
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, ID_TINT, w!("Tint colour…"));
        if let Ok(strength) = CreatePopupMenu() {
            for value in STRENGTHS {
                let checked = if value == settings.strength { MF_CHECKED } else { MF_STRING };
                let label: Vec<u16> = format!("{value}%").encode_utf16().chain([0]).collect();
                let _ = AppendMenuW(
                    strength,
                    MF_STRING | checked,
                    ID_STRENGTH + value as usize,
                    PCWSTR(label.as_ptr()),
                );
            }
            let _ = AppendMenuW(menu, MF_POPUP, strength.0 as usize, w!("Tint strength"));
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, ID_QUIT, w!("Quit"));

        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        // Without this the menu does not close when the user clicks elsewhere.
        let _ = SetForegroundWindow(window);
        let _ = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            cursor.x,
            cursor.y,
            None,
            window,
            None,
        );
        let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
    }
}

fn on_command(window: HWND, id: usize) {
    match id {
        ID_QUIT => unsafe {
            let _ = DestroyWindow(window);
        },
        ID_TINT => pick_tint(window),
        _ if (ID_LOOK..ID_LOOK + Look::ALL.len()).contains(&id) => {
            change(|s| s.look = Look::ALL[id - ID_LOOK]);
        }
        _ if (ID_STRENGTH..=ID_STRENGTH + 100).contains(&id) => {
            change(|s| s.strength = (id - ID_STRENGTH) as u8);
        }
        _ => {}
    }
}

fn change(f: impl FnOnce(&mut Settings)) {
    with_app(|app| {
        f(&mut app.settings);
        app.settings.save();
        accent::apply(&app.settings);
        tray(app, NIM_MODIFY);
    });
}

fn pick_tint(window: HWND) {
    let Some((tint, mut custom)) = with_app(|app| (app.settings.tint, app.custom_colors)) else {
        return;
    };
    let rgb_to_colorref = |c: u32| COLORREF((c & 0xff) << 16 | (c & 0xff00) | (c >> 16 & 0xff));
    let mut dialog = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: window,
        rgbResult: rgb_to_colorref(tint),
        lpCustColors: custom.as_mut_ptr(),
        Flags: CC_RGBINIT | CC_FULLOPEN,
        ..Default::default()
    };
    // The dialog runs its own message loop, which can reach window_proc: hold no borrow here.
    let picked = unsafe { ChooseColorW(&mut dialog) }.as_bool();
    with_app(|app| app.custom_colors = custom);
    if picked {
        let c = dialog.rgbResult.0;
        let tint = (c & 0xff) << 16 | (c & 0xff00) | (c >> 16 & 0xff);
        change(|s| {
            s.tint = tint;
            // A colour with no strength would change nothing, which reads as broken.
            if s.strength == 0 {
                s.strength = 50;
            }
        });
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_TRAY => {
            let event = lparam.0 as u32;
            if event == WM_RBUTTONUP || event == WM_LBUTTONUP || event == WM_CONTEXTMENU {
                show_menu(window);
            }
            return LRESULT(0);
        }
        WM_COMMAND => {
            on_command(window, wparam.0 & 0xffff);
            return LRESULT(0);
        }
        WM_TIMER => {
            reapply();
            return LRESULT(0);
        }
        WM_INJECTED => {
            let problem = (lparam.0 != 0)
                .then(|| *unsafe { Box::from_raw(lparam.0 as *mut String) });
            with_app(|app| {
                app.problem = problem;
                tray(app, NIM_MODIFY);
            });
            return LRESULT(0);
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        _ => {}
    }

    // Explorer restarted: the tray icon and the tap are gone with the old one.
    let taskbar_created = with_app(|app| app.taskbar_created).unwrap_or(0);
    if taskbar_created != 0 && message == taskbar_created {
        with_app(|app| tray(app, NIM_ADD));
        start_injection(window);
        reapply();
        return LRESULT(0);
    }

    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}
