//! Diafano: a see-through, tinted Windows taskbar, from a tray icon. Each taskbar takes the
//! look of the state it is in (desktop, a maximised window, Start open, and so on).

#![windows_subsystem = "windows"]

mod accent;
mod detect;
mod inject;
mod install;
mod log;
mod settings;
mod startup;

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::SystemTime;

use windows::Win32::Foundation::{
    COLORREF, ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::Controls::Dialogs::{CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW, ChooseColorW};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFY_ICON_MESSAGE, NOTIFYICONDATAW,
    Shell_NotifyIconW, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CHILDID_SELF, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, EVENT_OBJECT_CLOAKED, EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE,
    EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND,
    EVENT_SYSTEM_MINIMIZESTART, GA_ROOT, GetAncestor, GetCursorPos, GetMessageW, GetSystemMetrics, HICON,
    HMENU, IDI_APPLICATION, IMAGE_ICON, KillTimer, LR_DEFAULTCOLOR, LoadIconW, LoadImageW, MF_CHECKED,
    MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MSG, OBJID_WINDOW, PostMessageW, PostQuitMessage,
    RegisterClassW, RegisterWindowMessageW, SM_CXSMICON, SM_CYSMICON, SW_SHOWNORMAL, SetForegroundWindow,
    SetTimer, TPM_BOTTOMALIGN, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WINDOW_EX_STYLE,
    WINEVENT_OUTOFCONTEXT, WM_APP, WM_COMMAND, WM_CONTEXTMENU, WM_DESTROY, WM_LBUTTONUP, WM_NULL,
    WM_POWERBROADCAST, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_OVERLAPPED,
};
use windows::core::{HSTRING, PCWSTR, w};

use settings::{Accent, Settings, State};

const WM_TRAY: u32 = WM_APP + 1;
/// Posted by the injection thread: lparam is a boxed error message, or 0 on success.
const WM_INJECTED: u32 = WM_APP + 2;

/// Re-applies the looks and checks the settings file. Explorer sometimes puts its own
/// accent back, and some changes (such as battery saver) come with no window event.
const TIMER_TICK: usize = 1;
const TICK_MS: u32 = 1000;
/// Window events come in bursts: they are handled at most this long after the first one.
const TIMER_SOON: usize = 2;
const SOON_MS: u32 = 50;

/// Menu ids: each state's submenu is `ID_STATE + state index * 100 + an item below`.
const ID_STATE: usize = 1000;
const ITEM_ENABLED: usize = 0;
const ITEM_ACCENT: usize = 1; // + index into Accent::ALL
const ITEM_TINT: usize = 10;
const ITEM_STRENGTH: usize = 20; // + index into STRENGTHS
const ITEM_LINE: usize = 30;
const ID_BOOT: usize = 900;
const ID_EDIT: usize = 901;
const ID_QUIT: usize = 999;

const STRENGTHS: [u8; 5] = [0, 25, 50, 75, 100];

struct App {
    window: HWND,
    icon: HICON,
    settings: Settings,
    /// When the settings file last changed, to notice edits made by hand.
    settings_changed: Option<SystemTime>,
    taskbar_created: u32,
    /// Why the taskbar could not be reached, if it could not.
    problem: Option<String>,
    custom_colors: [COLORREF; 16],
    soon_pending: bool,
    /// The state each taskbar was last given, for the log.
    states: HashMap<usize, State>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|app| app.try_borrow_mut().ok()?.as_mut().map(f))
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("--install") => return install::install(),
        Some("--uninstall") => return install::uninstall(),
        _ => {}
    }
    unsafe {
        let _instance_lock = CreateMutexW(None, true, w!("Local\\Diafano"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        // For IAppVisibility (is Start open?).
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);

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

        // The icon embedded by build.rs, at the tray's size.
        let icon = LoadImageW(
            Some(module.into()),
            // MAKEINTRESOURCE(1): the id, not a pointer to text.
            PCWSTR(std::ptr::without_provenance(1)),
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_DEFAULTCOLOR,
        )
        .map(|h| HICON(h.0))
        .or_else(|_| LoadIconW(None, IDI_APPLICATION))
        .unwrap_or_default();
        APP.with(|app| {
            *app.borrow_mut() = Some(App {
                window,
                icon,
                settings: Settings::load(),
                settings_changed: settings_modified(),
                taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
                problem: None,
                custom_colors: [COLORREF(0x00ffffff); 16],
                soon_pending: false,
                states: HashMap::new(),
            })
        });

        with_app(|app| tray(app, NIM_ADD));
        start_injection(window);
        refresh();
        SetTimer(Some(window), TIMER_TICK, TICK_MS, None);
        for (first, last) in [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
            (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
        ] {
            SetWinEventHook(
                first,
                last,
                None,
                Some(on_window_event),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
        }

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

/// Works out each taskbar's state and gives it that state's look.
fn refresh() {
    with_app(|app| {
        let scene = detect::Scene::now();
        for taskbar in accent::taskbars() {
            let state = scene.state_for(taskbar, &app.settings);
            accent::apply(taskbar, app.settings.get(state));
            if app.states.insert(taskbar.0 as usize, state) != Some(state) {
                log::write(&format!("taskbar {:x}: {}", taskbar.0 as usize, state.key()));
            }
        }
    });
}

fn refresh_soon() {
    with_app(|app| {
        if !app.soon_pending {
            app.soon_pending = true;
            unsafe { SetTimer(Some(app.window), TIMER_SOON, SOON_MS, None) };
        }
    });
}

unsafe extern "system" fn on_window_event(
    _: HWINEVENTHOOK,
    event: u32,
    window: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if event == EVENT_SYSTEM_FOREGROUND {
        refresh_soon();
        return;
    }
    // Only whole top-level windows matter, not their parts, the caret or the cursor.
    if object != OBJID_WINDOW.0 || child != CHILDID_SELF as i32 || window.is_invalid() {
        return;
    }
    if unsafe { GetAncestor(window, GA_ROOT) } == window {
        refresh_soon();
    }
}

/// Picks up changes made to the settings file by hand.
fn reload_if_edited() {
    let changed = settings_modified();
    let edited = with_app(|app| app.settings_changed != changed).unwrap_or(false);
    if edited {
        with_app(|app| {
            app.settings = Settings::load();
            app.settings_changed = changed;
        });
        log::write("settings reloaded");
    }
}

fn settings_modified() -> Option<SystemTime> {
    std::fs::metadata(settings::path()?).ok()?.modified().ok()
}

fn start_injection(window: HWND) {
    let window = window.0 as usize;
    std::thread::spawn(move || {
        let result = inject::inject();
        log::write(&format!("injection: {result:?}"));
        // On failure the message carries the reason, which the window procedure takes back.
        let problem = match result {
            Ok(()) => 0,
            Err(problem) => Box::into_raw(Box::new(problem)) as isize,
        };
        unsafe {
            let _ = PostMessageW(Some(HWND(window as _)), WM_INJECTED, WPARAM(0), LPARAM(problem));
        }
    });
}

fn tray(app: &App, action: NOTIFY_ICON_MESSAGE) {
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
        None => "Diafano".to_string(),
    };
    let tip: Vec<u16> = tip.encode_utf16().take(data.szTip.len() - 1).collect();
    data.szTip[..tip.len()].copy_from_slice(&tip);
    unsafe {
        let _ = Shell_NotifyIconW(action, &data);
    }
}

fn append(menu: HMENU, id: usize, label: &str, checked: bool, enabled: bool) {
    let label: Vec<u16> = label.encode_utf16().chain([0]).collect();
    let mut flags = MF_STRING;
    if checked {
        flags |= MF_CHECKED;
    }
    if !enabled {
        flags |= MF_GRAYED;
    }
    unsafe {
        let _ = AppendMenuW(menu, flags, id, PCWSTR(label.as_ptr()));
    }
}

fn state_menu(state: State, settings: &Settings) -> Option<HMENU> {
    let a = settings.get(state);
    let base = ID_STATE + state.index() * 100;
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        if state != State::Desktop {
            append(menu, base + ITEM_ENABLED, "Enabled", a.enabled, true);
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        }
        for (i, accent) in Accent::ALL.iter().enumerate() {
            append(
                menu,
                base + ITEM_ACCENT + i,
                accent.label(),
                *accent == a.accent,
                true,
            );
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let tinted = a.accent != Accent::Normal;
        append(menu, base + ITEM_TINT, "Tint colour…", false, tinted);
        if let Ok(strength) = CreatePopupMenu() {
            for (i, value) in STRENGTHS.iter().enumerate() {
                append(
                    strength,
                    base + ITEM_STRENGTH + i,
                    &format!("{value}%"),
                    *value == a.strength,
                    true,
                );
            }
            let flags = if a.accent == Accent::Clear {
                MF_POPUP
            } else {
                MF_POPUP | MF_GRAYED
            };
            let _ = AppendMenuW(menu, flags, strength.0 as usize, w!("Tint strength"));
        }
        // Normal always has the line, as Windows draws it.
        append(menu, base + ITEM_LINE, "Show line", a.line || !tinted, tinted);
        Some(menu)
    }
}

fn show_menu(window: HWND) {
    let Some(settings) = with_app(|app| app.settings) else {
        return;
    };
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        for state in State::ALL {
            if let Some(submenu) = state_menu(state, &settings) {
                let label: Vec<u16> = state.label().encode_utf16().chain([0]).collect();
                let _ = AppendMenuW(menu, MF_POPUP, submenu.0 as usize, PCWSTR(label.as_ptr()));
            }
            if state == State::Desktop {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            }
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        append(menu, ID_BOOT, "Open at boot", startup::enabled(), true);
        append(menu, ID_EDIT, "Edit settings", false, true);
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        append(menu, ID_QUIT, "Quit", false, true);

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
        ID_BOOT => {
            if let Err(problem) = startup::set(!startup::enabled()) {
                log::write(&format!("open at boot: {problem}"));
            }
        }
        ID_EDIT => edit_settings(),
        _ if (ID_STATE..ID_STATE + State::ALL.len() * 100).contains(&id) => {
            let state = State::ALL[(id - ID_STATE) / 100];
            let item = (id - ID_STATE) % 100;
            match item {
                ITEM_ENABLED => change(|s| s.get_mut(state).enabled ^= true),
                ITEM_TINT => pick_tint(window, state),
                ITEM_LINE => change(|s| s.get_mut(state).line ^= true),
                _ if (ITEM_ACCENT..ITEM_ACCENT + Accent::ALL.len()).contains(&item) => {
                    change(|s| s.get_mut(state).accent = Accent::ALL[item - ITEM_ACCENT]);
                }
                _ if (ITEM_STRENGTH..ITEM_STRENGTH + STRENGTHS.len()).contains(&item) => {
                    change(|s| s.get_mut(state).strength = STRENGTHS[item - ITEM_STRENGTH]);
                }
                _ => {}
            }
        }
        _ => {}
    }
}

fn change(f: impl FnOnce(&mut Settings)) {
    with_app(|app| {
        f(&mut app.settings);
        app.settings.save();
        app.settings_changed = settings_modified();
    });
    refresh();
}

/// Opens the settings file in the user's editor. Saved edits are picked up by the tick.
fn edit_settings() {
    let Some(path) = settings::path() else { return };
    if !path.exists() {
        with_app(|app| {
            app.settings.save();
            app.settings_changed = settings_modified();
        });
    }
    let path = HSTRING::from(path.as_os_str());
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &path,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

fn pick_tint(window: HWND, state: State) {
    let Some((tint, mut custom)) = with_app(|app| (app.settings.get(state).tint, app.custom_colors)) else {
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
            let a = s.get_mut(state);
            a.tint = tint;
            // A colour with no strength would change nothing, which reads as broken.
            if a.strength == 0 && a.accent == Accent::Clear {
                a.strength = 50;
            }
        });
    }
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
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
            if wparam.0 == TIMER_SOON {
                unsafe {
                    let _ = KillTimer(Some(window), TIMER_SOON);
                }
                with_app(|app| app.soon_pending = false);
            } else {
                reload_if_edited();
            }
            refresh();
            return LRESULT(0);
        }
        WM_POWERBROADCAST => refresh_soon(),
        WM_INJECTED => {
            let problem = (lparam.0 != 0).then(|| *unsafe { Box::from_raw(lparam.0 as *mut String) });
            with_app(|app| {
                app.problem = problem;
                tray(app, NIM_MODIFY);
            });
            refresh();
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
        with_app(|app| {
            tray(app, NIM_ADD);
            app.states.clear();
        });
        start_injection(window);
        refresh();
        return LRESULT(0);
    }

    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}
