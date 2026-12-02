# Troubleshooting

## Where to look first

**The tray tooltip.** If Diafano could not reach the taskbar, the tooltip says why, for example `Diafano: the taskbar is not running`.

**The log**, at `%LOCALAPPDATA%\Diafano\diafano.log`. Lines from the app start with `[diafano <pid>]`, lines from the tap inside explorer with `[diafano_tap <explorer pid>]`. A healthy start looks like this:

```
[diafano 26036] injection: Ok(())
[diafano_tap 23112] connected, owner 26036          (first run since explorer started)
[diafano_tap 23112] new owner 26036                 (or: a later run took over)
[diafano_tap 23112] taskbar window 100968
[diafano_tap 23112] watching the visual tree: The operation completed successfully.
[diafano 26036] taskbar 100968: maximised_window
```

## Common problems

| Problem | Cause | Fix |
|---|---|---|
| **Opaque is black** | The tint colour defaults to black | Pick a colour with **Tint colour…** in that state's submenu |
| **Clear shows nothing different** | Clear with 0% strength is fully see-through, so with a dark window behind it the taskbar just looks dark | Raise **Tint strength**, or check over a light window |
| **The taskbar doesn't change at all** | The tap isn't connected | Check the log for `injection:`. An error there, or no `connected` / `new owner` line from the tap, means the tap never reached explorer |
| **A state never kicks in** | It's turned off, or a higher state applies | Check **Enabled** in its submenu, and the order in [Taskbar States](states.md#order). The log shows every state change |
| **The whole taskbar seems to vanish** | The taskbar is set to auto-hide, and Clear at 0% makes the hidden strip invisible | Expected. Hover the bottom of the screen to bring it up |
| **TranslucentTB won't start (it crashes with a XAML Diagnostics timeout)** | Explorer only takes one XAML diagnostics connection, and Diafano's tap holds it | Quit Diafano, then restart explorer or sign out before starting TranslucentTB |
| **A rebuild fails with "failed to remove file … diafano.exe"** | The exe is running | Quit Diafano and build again |
| **Changes to the tap's code don't take effect** | A running tap of the same protocol version is taken over, not replaced | Restart explorer, then start Diafano again |

## Restarting explorer

Some fixes need a fresh explorer. From PowerShell:

```powershell
Stop-Process -Name explorer -Force
```

Windows starts it again by itself within a few seconds. Open File Explorer windows will close.

## Known limitations

- **No blur or acrylic.** On build 26300 those accent modes draw solid black. See [DOCS.md](../DOCS.md#why-these-decisions).
- **Task View is matched by its English title** (`Task View`). On other display languages that state won't be detected.
- **Windows 10 is not supported.** Diafano is built and tested for the Windows 11 XAML taskbar.
- **No per-window rules** (TranslucentTB's `window_class` / `window_title` / `process_name` rules) and **no Aero Peek setting** (Windows 10 only).
- **One XAML diagnostics client per explorer.** Diafano and other tools that use XAML diagnostics can't share an explorer session.
- **The log grows by a line per state change** and is not trimmed. It is safe to delete at any time.
