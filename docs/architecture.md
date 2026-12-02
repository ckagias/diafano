# Architecture

## The two parts

| Part | Runs in | Job |
|---|---|---|
| `diafano.exe` (`app/`) | Its own process | Tray icon and menu, settings, working out each taskbar's state, setting the taskbar window's accent, loading the tap, install and uninstall |
| `diafano_tap.dll` (`tap/`) | `explorer.exe` | Finding the taskbar's XAML background and line, showing or hiding them per taskbar on request, and restoring them when `diafano.exe` ends |

A taskbar's look comes from both parts:

- **The window accent** (set by the app with `SetWindowCompositionAttribute`) gives the colour and see-through effect.
- **The XAML background** (hidden by the tap) would otherwise cover the accent completely.

| Look | Accent | XAML background | XAML line |
|---|---|---|---|
| Normal | `ACCENT_DISABLED` | Shown | Shown |
| Opaque | `ACCENT_ENABLE_GRADIENT`, tint at full alpha | Hidden | As set |
| Clear | `ACCENT_ENABLE_TRANSPARENTGRADIENT`, tint at the chosen strength | Hidden | As set |

## Source layout

| Path | Purpose |
|---|---|
| `app/src/main.rs` | Entry point, single-instance lock, hidden window, message loop, tray menu, window-event hooks, timers |
| `app/src/detect.rs` | Works out each taskbar's state from the windows on screen, Start, Search, Task View and battery saver. See [Taskbar States](states.md) |
| `app/src/accent.rs` | Finds the taskbar windows, sets their accent, and tells the tap what to show |
| `app/src/inject.rs` | Loads the tap into explorer, or takes over one already there |
| `app/src/settings.rs` | The looks, the states, and reading and writing `settings.ini`. See [Settings](settings.md) |
| `app/src/startup.rs` | Open at boot (the `Run` registry value) |
| `app/src/install.rs` | `--install` and `--uninstall`. See [Building and Installing](building-and-installing.md) |
| `app/src/log.rs` | The small log in `%LOCALAPPDATA%\Diafano\diafano.log` |
| `app/build.rs` | Embeds the icon and version info |
| `tap/src/lib.rs` | The tap: COM entry points, the visual tree watcher, the per-thread control windows, restore. See [The Explorer Tap](explorer-tap.md) |
| `tap/src/xaml.rs` | Hand-written bindings for the XAML diagnostics interfaces (`xamlOM.h`), which the `windows` crate does not include |
| `tap/src/log.rs` | The same log, written from inside explorer |
| `assets/diafano.ico` | The icon, drawn by `tools/make_icon.py` |

## From start to quit

1. **Start.** `diafano.exe` takes the `Local\Diafano` mutex (a second copy exits at once), creates a hidden top-level window (so it gets the `TaskbarCreated` broadcast), adds the tray icon and loads `settings.ini`.
2. **Reach explorer.** A background thread runs `inject::inject()`. If a tap of the same protocol version is already in the explorer that owns `Shell_TrayWnd`, it sends that tap `WM_HELLO` with its own process ID. Otherwise it calls `InitializeXamlDiagnosticsEx` to load the tap, passing its process ID as the initialization data.
3. **The tap starts.** Inside explorer, XAML diagnostics creates the tap's COM object and calls `SetSite`. The tap reads the owner process ID, subscribes to visual tree changes and starts waiting on the owner process. See [The Explorer Tap](explorer-tap.md).
4. **Refresh.** On every window event (debounced to 50 ms), every second, after injection and after a settings change, `refresh()` runs:
   - `detect::Scene::now()` gathers what's on screen once.
   - For each taskbar (`Shell_TrayWnd` and every `Shell_SecondaryTrayWnd`), `state_for()` picks its state, and `accent::apply()` sets the accent and posts `WM_SET_LOOK` to the tap.
5. **Explorer restarts.** The `TaskbarCreated` message re-adds the tray icon and injects into the new explorer.
6. **Quit.** The app resets the accents and removes the tray icon. The tap sees the process end and shows the background and line again. The same happens if the app crashes or is killed, minus the accent reset (the XAML background covers it anyway).

## Threads

| Thread | Process | What runs on it |
|---|---|---|
| Main | `diafano.exe` | The message loop: tray, menu, timers, window-event hooks (`WINEVENT_OUTOFCONTEXT`, so they arrive here), refresh |
| Injection | `diafano.exe` | `inject::inject()`, which can wait up to 30 s for explorer's XAML to be ready. Posts `WM_INJECTED` back when done |
| Explorer UI threads | `explorer.exe` | Tree-change callbacks, and the tap's control window (one per thread that holds a taskbar), so all XAML calls happen on the element's own thread |
| Advise | `explorer.exe` | Calls `AdviseVisualTreeChange` once, because calling it on the `SetSite` thread hangs |
| Owner watcher | `explorer.exe` | One per owner: waits on the `diafano.exe` process, then posts `WM_RESTORE` |

## Messages and timers in the app

| Name | Value | Meaning |
|---|---|---|
| `WM_TRAY` | `WM_APP + 1` | Tray icon events (click and right-click open the menu) |
| `WM_INJECTED` | `WM_APP + 2` | The injection thread finished. `lparam` is a boxed error message, or 0 |
| `TaskbarCreated` | Registered message | Explorer (re)started |
| `TIMER_TICK` | 1000 ms | Reload `settings.ini` if it changed, then refresh |
| `TIMER_SOON` | 50 ms, one-shot | Refresh after a burst of window events |
