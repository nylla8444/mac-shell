# Progress

Goal: a light macOS 27-style desktop for this PC. Top menu bar, dock and search box in one small Rust program.

Rules: reversible changes only, no admin prompts, never touch the RTX 4050, no stress tests, commit every working step.

- [x] Blurred glass without a browser engine or graphics device (measured 5.2 MB private, 2026-12-25)
- [x] Menu bar with working menus (tested live 2026-12-25: 14.8 MB private, gives the screen space back on quit)
- [x] Dock (tested live; tools/test-taskbar.ps1 passes 7 of 7: the Windows taskbar returns after quit, crash and restore)
- [x] Search box (tested live: tools/test-search.ps1 passes 13 of 13)
- [ ] Settings file with live reload
- [ ] Safe start, crash recovery, install and uninstall scripts
- [ ] Compare screenshots with macOS 27 Golden Gate, fix what looks off, list what still differs (user asked for this)
- [ ] Memory and CPU measured with everything running
- [ ] Morning report (REPORT.md)



