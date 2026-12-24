# mac-shell

A light desktop for Windows 11 that looks like macOS 27: a menu bar, a glass dock and a search box. One small Rust program, no web view, no graphics card needed, and nothing is injected into other programs.

![Dark](docs/dark.jpg)

## Install and remove

```powershell
cargo build --release
.\install.ps1        # no admin rights needed
.\uninstall.ps1      # puts everything back the way it was
```

`install.ps1` starts mac-shell with Windows, adds it to the Start menu, sets the wallpaper (`-KeepWallpaper` skips that) and turns off Windows' suggestions, ads and silent app installs (`-KeepSuggestions` skips that). It saves the old values first in `before.json`.

## Make it yours

Open `%USERPROFILE%\.config\mac-shell\config.toml`, or choose **Customize This Desktop** in the ⌘ menu. Saved changes apply within about two seconds.

| Setting | What it does |
|---|---|
| `look.theme` | `auto`, `light` or `dark` |
| `look.glass` | 0 is clear, 1 is strongly tinted (like the macOS 27 slider) |
| `look.corner` | corner roundness |
| `bar.height`, `bar.text`, `bar.clock_date`, `bar.clock_time` | size, text colour and clock format |
| `bar.show_cpu`, `bar.show_ram`, `bar.show_battery_percent` | extra readouts |
| `dock.size`, `dock.magnify`, `dock.gap` | icon size, growth under the mouse, space below |
| `dock.autohide`, `dock.autohide_delay` | slide away when not used, and how long the mouse rests at the bottom edge to bring it back |
| `dock.icon_plates`, `dock.hide_windows_taskbar` | behaviour |
| `search.hotkey`, `search.apps_hotkey`, `search.files`, `search.web` | shortcuts and what is searched |

Dock icons are listed in `pins.txt` in the same folder, one per line, in order. Right-click an icon to keep or remove it.

## Turn it off and on

- Off: **⌘ menu, Quit mac-shell**. The normal Windows taskbar comes back.
- On: press the Windows key, type `mac-shell` and press Enter.
- To stop it starting with Windows: **Settings, Apps, Startup**, then switch off mac-shell.

## Use

- **Alt+Space** opens search: apps, sums, Windows settings pages, files and the web.
- **Alt+A**, or the colourful first dock icon, shows all apps.
- Click a dock icon to open, switch to or minimise an app. Right-click for its windows and to quit it.
- To hide the dock when it is not used: right-click the space between its icons, or open the ⌘ menu, and choose **Turn Dock Hiding On**. Rest the mouse at the bottom edge of the screen to bring it back. Windows then get the full height.
- The two-slider icon next to the clock opens **Control Center**: Wi-Fi, Bluetooth, dark mode, brightness and sound. Drag or scroll the sliders. The small arrows open the list of networks and the Bluetooth settings.
- Scroll on the menu bar to change the volume.
- Tray icons of other programs: **⌘ menu, Show Windows Taskbar**.

## If something goes wrong

If mac-shell crashes, a tiny guard process brings the Windows taskbar back and starts it again, and gives up after three crashes in a minute. To bring the taskbar back by hand:

```powershell
& "$env:USERPROFILE\.config\mac-shell\mac-shell.exe" restore
```

## Limits

- Other programs' File and Edit menus cannot be shown in the bar, and windows keep Windows' own buttons. Both would need code injected into other programs, which can upset game anti-cheat software.
- Only the main screen is supported.
- Windows running as administrator cannot be minimised or closed from the dock.
- Notifications and the lock screen are still Windows' own.
- Control Center changes the brightness of the built-in screen only. The choice of a Wi-Fi network and passwords stay in Windows' own list.

## Tests

`cargo test` runs the unit tests. The scripts in `tools` test the running program: `test-taskbar`, `test-mouse`, `test-search`, `test-daily` and `test-hide` (`-Mouse` also moves the real mouse). `test-control` switches everything in Control Center and puts it back (run it in a normal terminal). Real clicks only happen while one of mac-shell's own windows is under the pointer (`guard.ps1`). `test-smooth` measures how evenly the dock follows the mouse, and `test-memory` what stays in memory after using the app grid. `test-start-menu.ps1` checks the Start menu entry (run it in a normal terminal), `test-install.ps1` checks that uninstalling restores every setting, and `measure.ps1` measures memory and CPU. Quit mac-shell before running them.
