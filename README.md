# Diafano

A faster, lighter take on TranslucentTB, written in Rust. *Diafano* is Greek for "transparent".

## First version

- Make the Windows taskbar clear, blurred or acrylic, with a tint colour.
- A tray icon to switch between the looks and to quit.
- Put the taskbar back as it was on exit, and also if Diafano crashes.

## What we already know (from the Limani project)

- On this PC (Windows build 26300), the classic `SetWindowCompositionAttribute` trick on
  `Shell_TrayWnd` does nothing. The taskbar's background is drawn by its own XAML.
- So, as TranslucentTB does today, Diafano has to run a small piece of code inside
  `explorer.exe` that changes the taskbar's XAML background (XAML diagnostics,
  `InitializeXamlDiagnosticsEx`).
- Build with the Windows toolchain. From WSL that's `cmd.exe /c "cargo build --release"`.
- The user often plays games on this PC. Don't run on-screen tests while a game is open.

## How it works

Diafano has two parts:

- **`diafano.exe`** (`app/`) is the tray icon. It sets the taskbar's accent (clear, blur or
  acrylic, with a tint) through `SetWindowCompositionAttribute`, and keeps it in place.
- **`diafano_tap.dll`** (`tap/`) is loaded into `explorer.exe` with `InitializeXamlDiagnosticsEx`.
  It sets the opacity of the `BackgroundFill` and `BackgroundStroke` rectangles inside
  `Taskbar.TaskbarFrame` to 0, so the accent shows through. It waits on the `diafano.exe`
  process, and when that process ends (quit, crash or killed) it puts the background back.

Explorer keeps a loaded DLL locked until it restarts, so `diafano.exe` copies the DLL to
`%LOCALAPPDATA%\Diafano\` under a name made from its contents and loads that copy.

Settings are saved in `%APPDATA%\Diafano\settings.ini`.

## Build and run

```
cargo build --release
target\release\diafano.exe
```

`diafano.exe` expects `diafano_tap.dll` in the same folder.
