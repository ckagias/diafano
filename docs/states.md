# Taskbar States

`app/src/detect.rs` decides which state each taskbar is in. It gathers everything once per refresh (`Scene::now()`), then picks a state per taskbar (`Scene::state_for()`).

## Order

A taskbar takes the first state that applies **and** is enabled, in this order (the same as TranslucentTB's):

1. Start opened
2. Search opened
3. Task View opened
4. Battery saver
5. Maximised window
6. Visible window
7. Desktop (always enabled, used when nothing else applies)

## How each state is detected

| State | Detected when | Per monitor |
|---|---|---|
| Start opened | The foreground window belongs to `StartMenuExperienceHost.exe`, or to `SearchHost.exe` / `SearchApp.exe` while `IAppVisibility::IsLauncherVisible` is true | Yes |
| Search opened | The foreground window belongs to `SearchHost.exe` or `SearchApp.exe` while the launcher is not visible | Yes |
| Task View opened | The foreground window has class `XamlExplorerHostIslandWindow` and title `Task View` | No, all taskbars |
| Battery saver | `GetSystemPowerStatus` reports `SystemStatusFlag == 1` | No, all taskbars |
| Maximised window | A window that counts (see below) is maximised (`IsZoomed`) on the taskbar's monitor | Yes |
| Visible window | A window that counts is on the taskbar's monitor | Yes |

**Start and Search on build 26300.** Both are drawn by `SearchHost.exe`, in a `Windows.UI.Core.CoreWindow` titled "Search", so the window alone can't tell them apart. `IAppVisibility::IsLauncherVisible` (from `CLSID_AppVisibility`) is true only for Start. On builds where Start still has its own process, `StartMenuExperienceHost.exe` is matched directly.

## Which windows count

A top-level window counts towards Visible window and Maximised window if it:

- is visible (`IsWindowVisible`) and not minimised (`IsIconic`)
- is not a tool window or a no-activate window (`WS_EX_TOOLWINDOW`, `WS_EX_NOACTIVATE`), which rules out most overlays
- is not cloaked by DWM (`DWMWA_CLOAKED`), which rules out windows on other virtual desktops and suspended Store apps
- has a non-empty rectangle
- is not a taskbar, the desktop (`Progman`, `WorkerW`) or Diafano's own window

## Monitors

Each window's monitor comes from its rectangle (`GetWindowRect`, then `MonitorFromRect` with `MONITOR_DEFAULTTONEAREST`). The taskbars are matched to monitors the same way.

## Finding the taskbars

The taskbars are `Shell_TrayWnd` (the main one) and every `Shell_SecondaryTrayWnd`, found with `FindWindow` / `FindWindowEx`. `EnumWindows` is not used for this: while Start or Search is open it does not list the main taskbar, so the main taskbar would miss the Start and Search states.

## When states are checked

| Trigger | Delay |
|---|---|
| Foreground change | Up to 50 ms |
| A top-level window is minimised, restored, shown, hidden, destroyed, moved, resized, cloaked or uncloaked | Up to 50 ms |
| Power status change (`WM_POWERBROADCAST`) | Up to 50 ms |
| Every second | Catches anything without an event |

Window events arrive through `SetWinEventHook` with `WINEVENT_OUTOFCONTEXT`, so nothing is loaded into other processes. Events for parts of windows, the caret and the cursor are ignored. A burst of events (dragging a window, for example) leads to at most one refresh every 50 ms.

## The log

Each time a taskbar changes state, a line like this goes to `%LOCALAPPDATA%\Diafano\diafano.log`:

```
[diafano 26036] taskbar 100968: start_opened
```

The number after `taskbar` is the taskbar window's handle. This is the quickest way to check what Diafano thinks is happening.
