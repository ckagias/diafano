# Settings

## settings.ini

Diafano's settings live in `%APPDATA%\Diafano\settings.ini`. The tray menu writes it; **Edit settings** opens it in your editor. Saved edits apply within a second, with no restart. If the file doesn't exist, Diafano uses the defaults below and writes the file on the first change.

The file has one section per state. Lines starting with `;` are comments. Unknown sections, keys and values are ignored, and anything missing keeps its default.

```ini
; Diafano settings. Saved changes apply straight away.
; accent: normal, opaque or clear. tint: #RRGGBB. strength: 0 to 100.

[desktop]
accent=clear
tint=#000000
strength=0
line=false

[maximised_window]
enabled=true
accent=normal
tint=#000000
strength=0
line=true
```

### Sections

| Section | State | Default |
|---|---|---|
| `[desktop]` | Desktop | Clear, no tint, no line |
| `[visible_window]` | Visible window | Off |
| `[maximised_window]` | Maximised window | On, Normal |
| `[start_opened]` | Start opened | On, Normal |
| `[search_opened]` | Search opened | Off |
| `[task_view_opened]` | Task View opened | Off |
| `[battery_saver]` | Battery saver | Off |

See [Taskbar States](states.md) for when each one applies.

### Keys

| Key | Values | Meaning |
|---|---|---|
| `enabled` | `true` / `false` | Whether this state is used. Not used for `[desktop]`, which is always on |
| `accent` | `normal`, `opaque`, `clear` | The look. `normal` is the taskbar as Windows draws it |
| `tint` | `#RRGGBB` | The tint colour. Used by `opaque` and `clear` |
| `strength` | `0` to `100` | How strong the tint is, in percent. Used by `clear` only: `opaque` is always 100 |
| `line` | `true` / `false` | Show the thin line along the taskbar's top edge. `normal` always shows it |

The tray menu offers strengths of 0, 25, 50, 75 and 100%; the file accepts any whole number from 0 to 100.

## Other files

| Path | What it is |
|---|---|
| `%APPDATA%\Diafano\settings.ini` | The settings above |
| `%LOCALAPPDATA%\Diafano\diafano.log` | A short log from both parts: injection results, taskbar state changes, restores. See [Troubleshooting](troubleshooting.md) |
| `%LOCALAPPDATA%\Diafano\diafano_tap_<hash>.dll` | The copy of the tap that explorer loads. Older copies are deleted the next time a tap is loaded, once explorer no longer holds them |
| `%LOCALAPPDATA%\Programs\Diafano\` | The installed `diafano.exe` and `diafano_tap.dll` |
| `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Diafano.lnk` | The Start menu shortcut, which also makes Windows search find Diafano |

## Registry

Diafano only writes under `HKEY_CURRENT_USER`.

| Key | Value | Written by |
|---|---|---|
| `Software\Microsoft\Windows\CurrentVersion\Run` | `Diafano` = `"<path>\diafano.exe"` | **Open at boot**. Task Manager lists it under Startup apps |
| `Software\Microsoft\Windows\CurrentVersion\Uninstall\Diafano` | `DisplayName`, `DisplayVersion`, `Publisher`, `DisplayIcon`, `InstallLocation`, `UninstallString`, `NoModify`, `NoRepair`, `EstimatedSize` | `--install`. Settings > Apps lists it |

`--uninstall` removes both, along with every file above except tap copies explorer still holds, which go when explorer restarts.
