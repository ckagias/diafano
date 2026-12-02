# Documentation

Technical reference for how Diafano works and why it's built the way it is. `README.md` is the pitch. This is the manual. This covers how the parts fit together.

## Contents

- [Architecture](docs/architecture.md): the two parts, the source layout, and what happens from start to quit
- [The Explorer Tap](docs/explorer-tap.md): the DLL inside explorer.exe, how it finds the taskbar's XAML, its messages, and how it restores the taskbar
- [Taskbar States](docs/states.md): how each state is detected and which one wins
- [Settings](docs/settings.md): every setting in `settings.ini`, the files Diafano writes, and the registry entries it uses
- [Building and Installing](docs/building-and-installing.md): the build, the embedded resources, the icon, and `--install` / `--uninstall`
- [Troubleshooting](docs/troubleshooting.md): the log, common problems, and known limitations

## Why these decisions

**Changing the taskbar from inside explorer.exe.** On Windows 11 the taskbar's background is a XAML `Rectangle` (`BackgroundFill`) drawn over the window. Setting the window's accent with `SetWindowCompositionAttribute` from outside works, but the XAML covers it, so it looks as if nothing happened. The only way to remove that rectangle is from inside explorer, through XAML diagnostics (`InitializeXamlDiagnosticsEx`), which is what TranslucentTB does too. See [The Explorer Tap](docs/explorer-tap.md).

**Two parts, split by what needs to be inside explorer.** Only the XAML work runs in explorer (`diafano_tap.dll`). Everything else (detecting states, the accent, the tray, settings) runs in `diafano.exe`. Code inside explorer can take the taskbar down if it fails, so it is kept small, never panics, and does nothing until asked.

**The tap restores the taskbar, not the app.** If `diafano.exe` crashed, it couldn't put the background back. The tap waits on the `diafano.exe` process handle instead, so any way the app ends (quit, crash, killed) leads to the same restore.

**One XAML diagnostics connection per explorer, for its whole life.** A second connection to the same explorer can crash it: Windows' XAML code fails fast with `E_UNEXPECTED` when a new connection walks a tree that included Task View while an earlier connection was open. So the tap connects once and stays. A later `diafano.exe` finds the tap's window and takes it over with a `WM_HELLO` message instead of injecting again.

**No XAML calls inside the tree callback.** XAML reports tree changes while it is building the tree. Calling back into it from there (to read a property or set one) risks the same fail-fast. The callback only records what it saw and posts a message to its own window on the same thread; the work runs once XAML is done.

**Clear and Opaque only, no blur or acrylic.** On build 26300 the accent's blur and acrylic modes draw solid black, even with Transparency effects on, in any window, not just the taskbar. The DWM system backdrop (`DWMWA_SYSTEMBACKDROP_TYPE`) does work in ordinary windows, but on the taskbar it looked no different from Clear. Rather than ship looks that don't work, Diafano has Normal, Opaque and Clear.

**A copy of the tap, named after its contents.** Explorer keeps a loaded DLL locked until it restarts, which would block rebuilding or updating Diafano. `diafano.exe` copies the DLL to `%LOCALAPPDATA%\Diafano\diafano_tap_<hash>.dll` and loads that copy.

**Polling once a second as well as listening for events.** Window events (foreground, minimise, show, hide, move, cloak) drive most changes within 50 ms. A one-second tick catches what has no event (battery saver, an accent explorer put back) and picks up settings file edits.

**A hand-rolled INI file, not JSON or TOML.** The settings are seven small sections of five keys. A parser for that is a few dozen lines, and avoids pulling in `serde` and a format crate for a program whose point is being small.

**Per-user install with no installer framework.** `diafano.exe --install` does what an installer would (copy, Start menu shortcut, Settings > Apps entry) in about 200 lines, needs no admin rights and adds nothing to download. MSIX would need signing; Inno Setup or WiX would add a build tool.

## Maintenance

Whenever a change adds, removes or alters a state, a setting, a message between the app and the tap, a file Diafano writes, or an architectural decision, update the relevant file here in the same change. Most changes only touch one of the linked files, not this index.
