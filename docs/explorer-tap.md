# The Explorer Tap

`diafano_tap.dll` runs inside `explorer.exe`. It is the only part of Diafano that can change the taskbar's XAML. Because a failure here can take the taskbar down, it is kept small, never panics, and only acts when asked.

## Loading

The app calls `InitializeXamlDiagnosticsEx` (exported by `Windows.UI.Xaml.dll`) with:

| Argument | Value |
|---|---|
| Endpoint name | `VisualDiagConnection1`, then 2, 3, … while the call answers `ERROR_ALREADY_EXISTS` (up to 100) |
| Process ID | The explorer that owns `Shell_TrayWnd` |
| TAP DLL | The copy in `%LOCALAPPDATA%\Diafano\diafano_tap_<hash>.dll` |
| TAP CLSID | `0706b608-1ca5-4cff-aa96-142cb2e8d0c5` (`CLSID_TAP`, the same in both parts) |
| Initialization data | The app's process ID, as text |

If explorer's XAML is not up yet (`ERROR_NOT_FOUND`, right after explorer starts), the app retries every 500 ms for up to 30 s.

Inside explorer, XAML diagnostics calls the tap's `DllGetClassObject`, creates the tap object and calls `IObjectWithSite::SetSite` with the diagnostics site. The tap then:

1. Gets `IXamlDiagnostics` and `IVisualTreeService2` from the site.
2. Reads the owner process ID with `GetInitializationData`.
3. Calls `AdviseVisualTreeChange` from a new thread (calling it on the `SetSite` thread hangs).
4. Starts a thread that waits on the owner process.

`DllCanUnloadNow` always answers `S_FALSE`: XAML diagnostics keeps a reference to the tap object, and unloading the DLL under it would crash explorer. The DLL stays loaded until explorer restarts. TranslucentTB's tap behaves the same way.

## Finding the background and the line

`AdviseVisualTreeChange` replays the whole existing tree as `Add` events, then reports changes as they happen. For each element, the tap records its parent and whether it is a `Taskbar.TaskbarFrame`. It looks for:

| Element | Type | Name | Diafano calls it |
|---|---|---|---|
| The background | `Windows.UI.Xaml.Shapes.Rectangle` | `BackgroundFill` | Fill |
| The top line | `Windows.UI.Xaml.Shapes.Rectangle` | `BackgroundStroke` | Line |

Only rectangles with a `Taskbar.TaskbarFrame` ancestor count. A rectangle waits as a candidate until its ancestry is known, in case it is reported before the elements above it.

**Which taskbar?** Each taskbar is its own XAML island. The root of a rectangle's tree is a `DesktopWindowXamlSource`; the tap gets it with `GetIInspectableFromHandle`, asks it for `IDesktopWindowXamlSourceNative::get_WindowHandle`, and takes that window's root (`GetAncestor(…, GA_ROOT)`), which is the `Shell_TrayWnd` or `Shell_SecondaryTrayWnd`. This is looked up once per root.

**Hiding and showing.** The tap finds the `Opacity` property's index from the element's property chain (`GetPropertyValuesChain`), because `GetPropertyIndex` answers `E_INVALIDARG` for every name on this build. To hide, it creates a `Windows.Foundation.Double` of `0` with `CreateInstance` and sets it with `SetProperty`. To show, it calls `ClearProperty`, which puts back whatever explorer had.

## Never calling XAML from the callback

`OnVisualTreeChange` runs while XAML is building or changing the tree. Calling back into XAML diagnostics from there (to look up a window, read a property or set one) can make XAML fail fast and take explorer down. So the callback only records the element and, when there are candidates, posts `WM_PROCESS` to the control window on the same thread. The real work runs from that message, after XAML has finished.

## Control windows and messages

The tap makes one message-only window of class `DiafanoTap2` on each explorer UI thread that holds a taskbar element. XAML must be changed on the element's own thread, so every request goes through these windows. The app finds them with `FindWindowEx(HWND_MESSAGE, …, "DiafanoTap2", …)`.

| Message | Value | From | Meaning |
|---|---|---|---|
| `WM_RESTORE` | `WM_APP + 1` | Owner watcher | Show everything this thread hid |
| `WM_SET_LOOK` | `WM_APP + 2` | The app | `wparam`: the taskbar window, or 0 for taskbars the tap could not match to a window. `lparam`: `SHOW_FILL` (1) and/or `SHOW_LINE` (2). A repeat of the current value is ignored |
| `WM_PROCESS` | `WM_APP + 3` | The tap itself | Handle the rectangles found since the last one |
| `WM_HELLO` | `WM_APP + 4` | A new `diafano.exe` | `wparam`: its process ID. It becomes the owner |

The `2` in `DiafanoTap2` is the protocol version. An app that speaks a different version won't find the window, and loads its own tap instead.

## Owners and restore

The tap always follows one `diafano.exe`, its owner, and waits on that process handle. When the owner ends, for any reason:

1. The tap forgets every requested look, so all taskbars show as Windows draws them.
2. It posts `WM_RESTORE` to each control window, and each one calls `ClearProperty` on the rectangles it hid.
3. It stays connected and keeps watching the tree, with no owner.

A later `diafano.exe` sends `WM_HELLO` and becomes the new owner. If a new owner arrives before the old one's watcher wakes up, the old watcher sees it is no longer the owner and does nothing.

## Why only one connection

A second XAML diagnostics connection to the same explorer can crash it. This was reproduced reliably on build 26300: connect, open Task View, disconnect, connect again, and explorer fails fast in `Windows.UI.Xaml.dll` with `E_UNEXPECTED` (exception `0xc000027b`) while the new connection replays the tree. A first connection after Task View had been used is fine. Taking over the existing tap with `WM_HELLO` avoids second connections entirely.

The same limit means another program that uses XAML diagnostics (TranslucentTB, for one) cannot connect to an explorer that already holds Diafano's tap, and the reverse. Restarting explorer, or signing out, clears it.

## Bindings

`tap/src/xaml.rs` declares the interfaces from the SDK's `xamlOM.h` with the `windows-core` `#[interface]` macro: `IVisualTreeServiceCallback`, `IVisualTreeServiceCallback2`, `IVisualTreeService`, `IVisualTreeService2`, `IXamlDiagnostics`, plus `IDesktopWindowXamlSourceNative`. The method order must match the header exactly, since a mismatch corrupts memory even when `QueryInterface` succeeds. Strings in structures passed *to* the tap are caller-owned BSTRs and are kept as raw pointers so they are never freed twice; strings in arrays returned *from* XAML (`PropertyChainValue`) belong to the tap and are freed after use.
