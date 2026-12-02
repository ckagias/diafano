# Diafano

A faster, lighter take on TranslucentTB, written in Rust. *Diafano* is Greek for "transparent".

## What it does

- Makes the Windows taskbar Normal, Opaque or Clear, with a tint colour and strength, and
  with or without the line along its top edge.
- Gives each taskbar the look of the state it is in, as TranslucentTB does: Desktop,
  Visible window, Maximised window, Start opened, Search opened, Task View opened and
  Battery saver. Each state except Desktop can be turned off; the first one that applies wins,
  in the order Start, Search, Task View, Battery saver, Maximised window, Visible window.
- A tray menu for all of it, plus Open at boot and Edit settings. Edits saved to the settings
  file apply within a second.
- Puts the taskbar back as it was on exit, and also if Diafano crashes or is killed.

Not copied from TranslucentTB: blur and acrylic (they draw solid black on build 26300), the
Aero Peek button (Windows 10 only), and per-window rules.

## What we already know (from the Limani project)

- On this PC (Windows build 26300), the classic `SetWindowCompositionAttribute` trick on
  `Shell_TrayWnd` does nothing. The taskbar's background is drawn by its own XAML.
- Start and Search are both drawn by `SearchHost.exe` on this build, in windows titled
  "Search"; `IAppVisibility::IsLauncherVisible` tells Start apart. While either is open,
  `EnumWindows` does not list the main taskbar, so taskbars are found with `FindWindowEx`.
- So, as TranslucentTB does today, Diafano has to run a small piece of code inside
  `explorer.exe` that changes the taskbar's XAML background (XAML diagnostics,
  `InitializeXamlDiagnosticsEx`).
- Build with the Windows toolchain. From WSL that's `cmd.exe /c "cargo build --release"`.
- The user often plays games on this PC. Don't run on-screen tests while a game is open.

## How it works

Diafano has two parts:

- **`diafano.exe`** (`app/`) is the tray icon. It watches window events to work out each
  taskbar's state, sets the taskbar window's accent through `SetWindowCompositionAttribute`,
  and tells the tap whether to show the background and the line.
- **`diafano_tap.dll`** (`tap/`) is loaded into `explorer.exe` with `InitializeXamlDiagnosticsEx`.
  It finds the `BackgroundFill` and `BackgroundStroke` (line) rectangles inside each
  `Taskbar.TaskbarFrame`, matches them to their taskbar window, and sets their opacity to 0 or
  back as `diafano.exe` asks (through messages to its `DiafanoTap2` windows). It waits on the
  `diafano.exe` process, and when that process ends (quit, crash or killed) it puts
  everything back. It then stays connected: the next `diafano.exe` takes it over instead of
  loading it again, because a second XAML diagnostics connection can crash explorer (seen
  after Task View had been open).

Explorer keeps a loaded DLL locked until it restarts, so `diafano.exe` copies the DLL to
`%LOCALAPPDATA%\Diafano\` under a name made from its contents and loads that copy.

Settings are saved in `%APPDATA%\Diafano\settings.ini`.

## Build and run

```
cargo build --release
target\release\diafano.exe
```

`diafano.exe` expects `diafano_tap.dll` in the same folder.

## Install

```
target\release\diafano.exe --install
```

This is a per-user install, with no admin rights needed. It copies both files to
`%LOCALAPPDATA%\Programs\Diafano`, adds a Start menu shortcut (so Windows search finds it)
and an entry in Settings > Apps, then starts Diafano. "Open at boot" in the tray menu adds it
to Task Manager's Startup apps. Running `--install` again from a new build updates it.

To remove it, use Settings > Apps > Installed apps, or run `diafano.exe --uninstall`.

The icon is drawn by `tools/make_icon.py` (`python3 tools/make_icon.py` rewrites
`assets/diafano.ico`); `app/build.rs` embeds it, with version info, using the Windows SDK's
`rc.exe`.
