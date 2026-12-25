# Progress

Goal: a light macOS 27-style desktop for this PC. Top menu bar, dock and search box in one small Rust program.

Rules: reversible changes only, no admin prompts, never touch the RTX 4050, no stress tests, commit every working step.

- [x] Blurred glass without a browser engine or graphics device (measured 5.2 MB private, 2026-12-25)
- [x] Menu bar with working menus (tested live 2026-12-25: 14.8 MB private, gives the screen space back on quit)
- [x] Dock (tested live; tools/test-taskbar.ps1 passes 7 of 7: the Windows taskbar returns after quit, crash and restore)
- [x] Search box (tested live: tools/test-search.ps1 passes 13 of 13)
- [x] Settings file with live reload (tools/test-mouse.ps1, 11 of 11)
- [x] Crash recovery, install and uninstall scripts (tools/test-taskbar.ps1, tools/test-install.ps1)
- [x] Compare screenshots with macOS 27 Golden Gate, fix what looks off, list what still differs (user asked for this)
- [x] Memory and CPU measured with everything running (tools/measure.ps1: about 22 MB private at start, about 40 MB after using the app grid, 0.1% of one core idle, 16% of one core while the dock animates)
- [x] Morning report (REPORT.md)
- [x] Smooth dock at the full 165 pictures per second, less memory after the app grid (tools/test-smooth.ps1, tools/test-memory.ps1)
- [x] Dock hiding with a menu switch (tools/test-hide.ps1, 18 of 18)
- [x] Control Center (tools/test-control.ps1, 20 of 20)
- [x] Notification Center with calendar (tools/test-center.ps1)
- [x] Drag dock icons to move, keep or remove them (tools/test-drag.ps1)
- [x] Alt+Tab as on a Mac (tools/test-switch.ps1)
- [x] Dock and menu bar stay while the screen is recorded (tools/test-full.ps1, 12 of 12)
- [x] A font close to Apple's: Inter (Apple's own is not licensed for Windows)
