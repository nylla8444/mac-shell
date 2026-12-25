# mac-shell

A light desktop for Windows 11 that looks like macOS 27: a menu bar, a glass dock, a search box, Control Center, Notification Center and app switching with Alt+Tab. One small Rust program, no web view, no graphics card needed, and nothing is injected into other programs.

![Dark](docs/dark.jpg)

![Notification Center in dark and light, with made-up notifications](docs/notifications.jpg)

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
| `look.font` | `Inter`, which comes with mac-shell, or the name of any installed font |
| `bar.height`, `bar.text`, `bar.clock_date`, `bar.clock_time` | size, text colour and clock format |
| `bar.show_cpu`, `bar.show_ram`, `bar.show_battery_percent` | extra readouts |
| `dock.size`, `dock.magnify`, `dock.gap` | icon size, growth under the mouse, space below |
| `dock.autohide`, `dock.autohide_delay` | slide away when not used, and how long the mouse rests at the bottom edge to bring it back |
| `dock.icon_plates`, `dock.hide_windows_taskbar` | behaviour |
| `switcher.enabled` | `false` gives Windows' own Alt+Tab back |
| `search.hotkey`, `search.apps_hotkey`, `search.files`, `search.web` | shortcuts and what is searched |

Dock icons are listed in `pins.txt` in the same folder, one per line, in order. Drag the icons to change the order, or right-click one to keep or remove it.

## Turn it off and on

- Off: **⌘ menu, Quit mac-shell**. The normal Windows taskbar comes back.
- On: press the Windows key, type `mac-shell` and press Enter.
- To stop it starting with Windows: **Settings, Apps, Startup**, then switch off mac-shell.

## Use

- **Alt+Space** opens search: apps, sums, Windows settings pages, files and the web.
- **Alt+A**, or the colourful first dock icon, shows all apps.
- Click a dock icon to open, switch to or minimise an app. Right-click for its windows and to quit it.
- Drag a dock icon to move it. Drag an open app to the left of the divider to keep it in the dock, and drag an icon high above the dock to remove it. Escape cancels.
- **Alt+Tab** switches between apps as on a Mac: tap it for the previous app, or hold Alt to see all of them. Tab, Shift+Tab, the arrows or the mouse choose, Escape cancels, Q quits and H hides the selected app.
- To hide the dock when it is not used: right-click the space between its icons, or open the ⌘ menu, and choose **Turn Dock Hiding On**. Rest the mouse at the bottom edge of the screen to bring it back. Windows then get the full height.
- The two-slider icon next to the clock opens **Control Center**: Wi-Fi, Bluetooth, dark mode, brightness and sound. Drag or scroll the sliders. The small arrows open the list of networks and the Bluetooth settings.
- Click the clock for **Notification Center**: your notifications, stacked by app, and a calendar. Click a stack to open it, the cross to clear it. It reads the same list as Windows, so what you clear is gone there too.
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
- The banners that pop up when a notification arrives, and the lock screen, are still Windows' own. Clicking a notification in Notification Center opens the app, not the exact message. Quick replies and Focus are only in Windows' own panel.
- The dock and the menu bar make way for full-screen apps. Recording the screen, for example with Snipping Tool, does not count as one, so they stay.
- In full-screen apps, and while a program running as administrator is in front, Windows' own Alt+Tab appears.
- Control Center changes the brightness of the built-in screen only. The choice of a Wi-Fi network and passwords stay in Windows' own list.

## Privacy

- mac-shell sends nothing over the internet. A web search opens in your browser.
- Alt+Tab needs a keyboard hook. It only reacts to Alt+Tab and the keys used while switching, and never stores a key or passes it on.
- Notifications are read only while Notification Center is open and are not saved.

## Tests

`cargo test` runs the unit tests. The scripts in `tools` test the running program: `test-taskbar`, `test-mouse`, `test-search`, `test-daily`, `test-full` (screen recording and full-screen apps), `test-center` (Notification Center, with made-up notifications), `test-drag` (moving dock icons) and `test-hide` (for both, `-Mouse` also uses the real mouse). `test-switch` presses the real Alt+Tab on small windows of its own, so leave the keyboard alone for 20 seconds. `test-control` switches everything in Control Center and puts it back (run it in a normal terminal). Real clicks only happen while one of mac-shell's own windows is under the pointer (`guard.ps1`). `test-smooth` measures how evenly the dock follows the mouse, and `test-memory` what stays in memory after using the app grid. `test-start-menu.ps1` checks the Start menu entry (run it in a normal terminal), `test-install.ps1` checks that uninstalling restores every setting, and `measure.ps1` measures memory and CPU. Quit mac-shell before running them.

## Credits

The text is set in [Inter](https://github.com/rsms/inter) by The Inter Project Authors, under the SIL Open Font License (`assets/Inter-LICENSE.txt`). Apple's own San Francisco is only licensed for Apple platforms. Inter is opened by mac-shell alone and is not installed in Windows, so other programs look the same as before.
