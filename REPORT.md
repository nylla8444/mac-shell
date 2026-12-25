# Report, 25 December 2026

Everything here was checked on this laptop that morning unless it says otherwise.

## Update, same day at about 19:10: the dock during a screen recording

While Snipping Tool recorded the whole screen, the hidden dock did not come up and the menu bar went behind the windows. Snipping Tool lays a frame over the screen that lets the mouse through, and Windows reports that as a full-screen app. mac-shell now looks at the windows itself when Windows reports one, and ignores such a frame unless a real full-screen app is in front (`src/full.rs`).

- `tools/test-full.ps1` copies the situation with a frame of its own. The version before fails 5 of its 12 checks, this one passes all 12.
- 46 unit tests pass, and the live tests for daily life (8), hiding (14) and Alt+Tab (27) pass again on this build. The other live tests were not repeated.

## Update, same day at about 18:40: the Inter font

All text of mac-shell is now set in Inter. The file comes from Google Fonts on GitHub and matches the checksum there. `look.font` chooses another one, and a name that does not exist gives Windows' own font. Measured with it: 13.7 MB after start (12.3 before), 24.7 MB after the app grid (24.1 before), 0.1% of one core when idle. 44 unit tests pass, and the live checks that depend on text sizes were run again: mouse 11, search 17, Notification Center 18, Alt+Tab 27.

## Update, same day at about 18:30: Control Center, Notification Center, dragging, Alt+Tab

- **Control Center**: Wi-Fi, Bluetooth, dark mode, brightness and sound, from the two-slider icon next to the clock.
- **Notification Center**: a click on the clock shows the notifications Windows keeps, stacked by app, and a calendar.
- **Dock**: icons can be dragged to a new place, into the pinned part, or out of the dock.
- **Alt+Tab**: one icon per app, as on a Mac.

| Measured between 18:11 and 18:25 on the build in daily use | |
|---|---|
| Unit tests | 43 pass |
| Live checks | 159 pass: mouse 11, taskbar 8, hiding 14, search 17, daily life 8, Notification Center 18, dragging 23, Alt+Tab 27, Control Center 20, Start menu 6, launch 7 |
| Memory after start (private) | 12.3 MB, plus 1.5 MB for the guard process |
| Memory after scrolling through the app grid four times | 24.1 MB |
| Dock pictures per second during a sweep | 163, at 21% of one core |
| CPU when idle | 0.1% of one core |
| Program size | 872 KB |

- One idle measurement of 30 seconds gave 9.5% of one core. It did not come back in a second 30 second run (with the mouse position written down) or with the mouse resting on the dock. That is about 14 seconds of dock animation, so probably the mouse was moving over the dock of the test copy. This was not proven.
- Alt+Tab had two faults that only showed in some runs, both fixed: a second switch within an eighth of a second could be undone, and the window that came to the front could open its menu bar. All nine complete test runs since then pass.
- An early test of Control Center clicked and typed keys in a browser window by mistake, because its own window had closed. Real clicks and keys now only happen while a window of the test is under the pointer or in front (`tools/guard.ps1`).
- Not run again on this build: the full install and uninstall cycle (`tools/test-install.ps1`).

## Update, same day at about 16:20

| | Before | Now |
|---|---|---|
| Dock pictures per second while the mouse sweeps over it (the screen shows 165) | 123, uneven | 163, even |
| Longest wait between two pictures | 27 ms | 16 ms |
| CPU during that sweep | 59% of one core | 22% of one core |
| Memory after start (private) | 21.0 MB | 12.2 MB |
| Memory after scrolling through the whole app grid three times | 83.0 MB | 25.7 MB |

- The dock redrew on mouse messages and a slow timer, and drew every shape again each time. It now draws once per screen refresh and only copies finished pictures.
- **Correction:** the memory figure below (about 40 MB after using the app grid, levels off) was too low. That test never scrolled the grid. The copy in daily use had grown to 93 MB. Windows' icon code was keeping that memory, so it now runs in a helper process that closes about a second after the last icon.
- New: the dock can hide when it is not used. It is switched on in the settings of this PC.
- 14 unit tests and 64 live checks pass on this build: taskbar 7, mouse 11, search 13, daily life 8, launch 7, hiding 18 (4 of them with the real mouse).

## Update, same day at about 16:40: the shake near the Recycle Bin

The dock shook when the mouse crossed a divider, most visibly next to the Recycle Bin. The layout left the divider gap out of its sums, so the whole row jumped there. `test-smooth` had not caught it: it only looked at timing, and its sweep ended just before the bin.

| Sweep over the whole dock, both ways (`tools/test-smooth.ps1`) | Before | Now |
|---|---|---|
| Largest jump of the last icon between two pictures | 27.0 pixels (mouse moved 8.8) | 5.9 pixels (mouse moved 11.1) |
| Pictures in which it moved the wrong way | 236 of 615 | 0 of 612 |

Each icon's place now depends only on its own distance to the mouse. A unit test slides the mouse over the dock in quarter pixels and fails on any jump. 15 unit tests and the same 64 live checks pass on this build.

## Update, same day at about 16:50: Alt+A

Alt+A opens the app grid, and closes it again. While one of the two is open, the other shortcut switches to it. The setting is `apps_hotkey` under `[search]`. Tested with real key presses; `test-search` now has 17 checks.

## Update, same day at about 17:00: Start menu

- mac-shell is in the Start menu, so it can be started again after **Quit mac-shell**. `install.ps1` adds the entry and `uninstall.ps1` removes it (both use `tools/start-menu.ps1`). Tested by adding, removing and using the entry with `tools/test-start-menu.ps1`. The full install and uninstall cycle was not run again after this change.
- Fixed: starting mac-shell while it was already running brought the Windows taskbar back over the dock.

The numbers and tests further down describe the first version from that morning.

## What is running now

mac-shell, a 534 KB Rust program: menu bar, dock, search box and app grid in the style of macOS 27. It starts with Windows. The Windows taskbar is hidden while it runs.

| Measured at about 06:50 with `tools/measure.ps1` | |
|---|---|
| Memory after start | 21.1 MB private, plus 1.6 MB for the guard process |
| Memory after using the app grid | about 40 MB private (it levels off, checked over six openings) |
| CPU when idle | 0.09% of one core |
| CPU while the dock animates | 15.5% of one core |

It runs on top of Windows, so it adds this memory. It does not remove Explorer or any other part of Windows.

## Tests

11 unit tests and 46 live checks pass on this build: taskbar 7, mouse 11, search 13, daily life 8, launch 7. The uninstaller was tested too: every setting `status.ps1` reads was the same as before the install.

## Compared with macOS 27 Golden Gate

Compared by eye and by measuring published screenshots (Six Colors and MacStories reviews, September 2026), not a real Mac.

Fixed after comparing: dock icon size and spacing, dividers between pinned, open and bin, soft shadows, a marked title for the open menu, sliding between menus, menu text position, a clearer dock than menus, dark tiles behind white icons.

Still different:

- Windows keep Windows' own title bars and buttons, and other programs' File and Edit menus are not in the bar. Both need code injected into other programs.
- The font is Inter since the evening, not Apple's San Francisco, which is licensed for Apple platforms.
- The glass blurs and tints but does not bend light at the edges like Liquid Glass.
- Third-party icons sit on white tiles. macOS shows redesigned icons where the maker supplies one.
- Notification banners and the lock screen are Windows' own. (Control Center, Notification Center, dragging dock icons and Alt+Tab were added in the evening, see the top.)
- No Siri and no window previews.

## Windows settings changed

- Off: silent app installs, tips, suggestions, ads in Start and File Explorer, the "finish setting up" screen, the advertising ID (15 values, listed in `tools/common.ps1`).
- Wallpaper: was `C:\WINDOWS\Web\Wallpaper\ThemeA\img20.jpg`, now our own `dunes-dark.png`.
- Added: a `mac-shell` startup entry and a Start menu entry for this user.
- Undo all of it: `.\uninstall.ps1`.

Changed earlier, at your request: MongoDB starts manually (undo as admin: `Set-Service MongoDB -StartupType Automatic`) and Acer's usage-data program is uninstalled.

Changed on 25 December 2026, with your approval: the scheduled task "Software Update Application" is disabled. It ran with high rights and pointed to a missing file in a folder that normal users can create. Undo as admin: `Enable-ScheduledTask -TaskName "Software Update Application"`.

Changed on 25 December 2026 at 18:43, at your request: Samsung Magician and Google Play Games no longer start by themselves. The services `SamsungMagicianSVC`, `CMigrationService` and `GooglePlayGamesServices-26.12.188.0` start manually, and the scheduled tasks `SamsungMagician` and `Google Play Games Notifier` are disabled. Opening Google Play Games enables its task again. Undo as admin: `Set-Service <name> -StartupType Automatic` for each service and `Enable-ScheduledTask -TaskName <name>` for each task.

## Needs an administrator, so not done

- Unused VPN services (WARP, Tailscale, Windscribe), Acer Jumpstart and Planet9.
- Two Acer services seem to leak handles. Restarting Windows resets them.

## Not checked

- Starting after a real restart or sign-in. The startup entry is in place, and the same program was started through Explorer successfully.
- Real games and anti-cheat software. mac-shell injects nothing, and a full-screen test window worked.
- A second monitor, waking from sleep, and the Sleep, Restart and Shut Down menu items.
- Use by hand: apart from the Alt+Space key press, the tests sent mouse and key messages to our own windows.
