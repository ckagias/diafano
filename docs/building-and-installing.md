# Building and Installing

## Requirements

- Rust (stable) with the `x86_64-pc-windows-msvc` target, and the MSVC build tools
- The Windows 10/11 SDK, for `rc.exe` (optional: without it the build works but the exe has no icon or version info)
- Python 3, only to redraw the icon

## Building

```
cargo build --release
```

The workspace has two crates:

| Crate | Output | Notes |
|---|---|---|
| `app` | `target\release\diafano.exe` | Windows subsystem (no console window) |
| `tap` | `target\release\diafano_tap.dll` | `cdylib`, exports `DllGetClassObject` and `DllCanUnloadNow` |

The release profile uses LTO, one codegen unit, `panic = "abort"` and stripped symbols. Code in the tap must not panic regardless: a panic inside explorer would end explorer.

From WSL, Cargo has to run on the Windows side:

```
cmd.exe /c "cargo build --release"
```

A rebuild fails with "failed to remove file … diafano.exe" while that exe is running. Quit Diafano first. The DLL does not have this problem, because explorer loads a copy (see below).

## Embedded resources

`app/build.rs` writes a resource script and compiles it with the newest x64 `rc.exe` under `C:\Program Files (x86)\Windows Kits\10\bin`. The `.res` file is linked into `diafano.exe`. It contains:

- **Icon 1:** `assets/diafano.ico`. Used for the exe, the Start menu shortcut, Settings > Apps, Task Manager and the tray icon.
- **Version info:** `FileDescription`, `ProductName`, `CompanyName` and `InternalName` set to Diafano, and the version from `Cargo.toml`. Task Manager's Startup apps shows the name and publisher from here.

## The icon

`tools/make_icon.py` draws the icon (a translucent rounded bar with three dots) with signed distance fields and writes `assets/diafano.ico` with PNG images at 16, 20, 24, 32, 40, 48, 64 and 256 pixels. It uses only the Python standard library.

```
python3 tools/make_icon.py
```

## How the tap is loaded

`diafano.exe` expects `diafano_tap.dll` next to it. Before loading it, it copies it to `%LOCALAPPDATA%\Diafano\diafano_tap_<hash>.dll`, where `<hash>` is an FNV-1a hash of the file's contents, and loads that copy. Explorer keeps a loaded DLL locked until it restarts, so this way a rebuilt or updated DLL never collides with the one explorer holds. Copies explorer has let go of are deleted the next time a tap is loaded.

A tap that is already in explorer and speaks the same protocol is taken over rather than loaded again; see [The Explorer Tap](explorer-tap.md#owners-and-restore). So after changing the tap's code, explorer has to restart (or the protocol version in `DiafanoTap2` has to change) before the new code runs.

## Installing

```
diafano.exe --install
```

1. Closes a running Diafano (by posting `WM_CLOSE` to its window) and waits up to 5 s for it to exit.
2. Copies `diafano.exe` and `diafano_tap.dll` to `%LOCALAPPDATA%\Programs\Diafano`, unless it is already running from there.
3. Creates `Diafano.lnk` in the user's Start menu `Programs` folder (`IShellLinkW`).
4. Writes the `Uninstall\Diafano` registry key, so it appears in Settings > Apps.
5. If **Open at boot** was on for any copy, points it at the installed copy.
6. Starts the installed copy and shows a confirmation.

No admin rights are needed: everything goes under the user's profile and `HKEY_CURRENT_USER`.

## Uninstalling

```
diafano.exe --uninstall
```

Also what **Settings > Apps > Diafano > Uninstall** runs.

1. Closes a running Diafano, which restores the taskbar.
2. Removes the Open at boot value, the Start menu shortcut and the `Uninstall\Diafano` key.
3. Deletes `%APPDATA%\Diafano` and `%LOCALAPPDATA%\Diafano`. Tap copies explorer still holds stay until it restarts.
4. Starts a hidden `cmd` that waits 2 s and deletes `%LOCALAPPDATA%\Programs\Diafano`, since the uninstaller may be running from there.
