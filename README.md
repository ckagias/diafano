# Diafano

### A fast, light way to make the Windows 11 taskbar clear, tinted or solid, written in Rust

[About](#about) • [Features](#features) • [Highlights](#highlights) • [Taskbar States](#taskbar-states) • [Installation](#installation) • [Usage](#usage) • [Building](#building) • [Dependencies](#dependencies) • [Documentation](#documentation) • [License](#license)

---

## About

Diafano (Greek for "transparent") is a lighter take on [TranslucentTB](https://github.com/TranslucentTB/TranslucentTB). It changes how the Windows 11 taskbar looks, and gives each taskbar the look that fits what's on its screen: clear over the desktop, the normal Windows look when a window is maximised, a colour of your choice while Start is open, and so on.

It is a tray icon and a small helper DLL, nothing more. On the same PC, it used about a sixth of TranslucentTB's memory and under a third of its CPU time (see [Highlights](#highlights)).

If you find this useful, consider leaving a star.

---

## Features

- **Three looks:** Normal (as Windows draws it), Opaque (a solid colour) and Clear (see-through, with an optional tint)
- **Tint colour and strength** for Clear, and a colour for Opaque
- **The taskbar's top line**, shown or hidden per look
- **Seven states**, each with its own look: Desktop, Visible window, Maximised window, Start opened, Search opened, Task View opened and Battery saver
- **Per monitor:** each taskbar follows what's open on its own screen
- **Tray menu** for everything, plus **Open at boot** and **Edit settings**
- **A settings file** that applies saved edits within a second, with no restart
- **Restores the taskbar** on quit, and also if Diafano crashes or is killed
- **Installs per user** with no admin rights, and shows up in Start, Windows search, Settings > Apps and Task Manager's Startup apps

### Highlights

**Small and quiet.** Measured side by side with TranslucentTB 2026.2 on the same PC, each running alone on a freshly restarted explorer, over 60 seconds after a 30-second settle:

| | Diafano | TranslucentTB |
|---|---|---|
| Memory (working set) | 12.2 MB | 80.5 MB |
| Private memory | 2.2 MB | 35.2 MB |
| CPU time | 0 to 94 ms per minute | 344 ms per minute |
| Threads | 3 | 24 |
| DLL loaded into explorer | 180 KB | 568 KB |
| On disk | 0.5 MB | 3.7 MB, plus framework packages |

**Crash-safe.** The part inside explorer.exe watches the Diafano process. When it ends for any reason (quit, crash, killed from Task Manager), the taskbar goes straight back to normal.

**Built for current Windows 11.** On recent builds the taskbar's background is drawn by its own XAML, so the classic `SetWindowCompositionAttribute` trick shows nothing on its own. Diafano hides that XAML background from inside explorer.exe, as TranslucentTB does, and handles quirks of build 26300 such as Start and Search sharing one process.

**No runtime dependencies.** One `.exe` and one `.dll`, built with the [`windows`](https://github.com/microsoft/windows-rs) crate. No .NET, no WinUI packages, no installer framework.

---

## Taskbar States

Each taskbar is in one state at a time. The first state in this table that applies and is enabled wins; when none does, the taskbar shows Desktop.

| State | When it applies | Default |
|---|---|---|
| Start opened | Start is open on this taskbar's monitor | Normal |
| Search opened | Search is open on this taskbar's monitor | Off |
| Task View opened | Task View (Win + Tab) is open | Off |
| Battery saver | Energy saver is on | Off |
| Maximised window | A window is maximised on this taskbar's monitor | Normal |
| Visible window | Any window is open on this taskbar's monitor | Off |
| Desktop | None of the above (always enabled) | Clear, no tint |

Each state has its own look, tint colour, tint strength and line setting. See [Settings](docs/settings.md) for the full reference.

---

## Installation

### Requirements

- Windows 11, 64-bit (developed and tested on build 26300)

### Install

1. Build Diafano (see [Building](#building)), or get `diafano.exe` and `diafano_tap.dll` from a release.
2. With both files in the same folder, run:
   ```
   diafano.exe --install
   ```

This copies Diafano to `%LOCALAPPDATA%\Programs\Diafano`, adds it to the Start menu (so Windows search finds it) and to **Settings > Apps > Installed apps**, then starts it. No admin rights are needed. Running `--install` again from a newer build updates it in place.

### Uninstall

Use **Settings > Apps > Installed apps > Diafano > Uninstall**, or run `diafano.exe --uninstall`. This closes Diafano, which restores the taskbar, and removes its files, shortcut, startup entry and settings.

---

## Usage

Diafano lives in the tray, as a blue bar with three dots. Click or right-click it for the menu:

| Menu item | What it does |
|---|---|
| **Desktop**, **Visible window**, … | One submenu per state: Enabled (all but Desktop), Normal / Opaque / Clear, Tint colour…, Tint strength and Show line |
| **Open at boot** | Starts Diafano when you sign in. It then appears in Task Manager's Startup apps |
| **Edit settings** | Opens `%APPDATA%\Diafano\settings.ini` in your editor. Saved changes apply within a second |
| **Quit** | Closes Diafano and puts the taskbar back as Windows draws it |

Tips:

- **Opaque** uses the tint colour at full strength. Pick a colour first, or it will be black.
- **Clear** at 0% strength is fully see-through.
- **Normal** always shows the line, as Windows does.

---

## Building

Diafano builds with the stable Rust toolchain for `x86_64-pc-windows-msvc`. The build uses the Windows SDK's `rc.exe` to embed the icon and version info; without it the build still works, just without them.

```
cargo build --release
```

This produces `target\release\diafano.exe` and `target\release\diafano_tap.dll`. Run the exe straight from there, or install it with `--install`.

From WSL, run Cargo through Windows: `cmd.exe /c "cargo build --release"`.

See [Building and Installing](docs/building-and-installing.md) for the details.

---

## Dependencies

| Crate | Purpose |
|---|---|
| [windows](https://github.com/microsoft/windows-rs) | Win32 and COM APIs: windows, tray, registry, shell links, DWM, power status |
| [windows-core](https://github.com/microsoft/windows-rs) | COM interface declarations and implementations for the XAML diagnostics bindings |

---

## Documentation

| File | Content |
|---|---|
| [DOCS.md](DOCS.md) | Technical reference: how Diafano works and why it's built the way it is |
| [README.md](README.md) | Features, states, installation and usage |

---

## License

This project is licensed under the [MIT License](LICENSE).
