#![windows_subsystem = "windows"]
//! mac-shell: a light macOS-style menu bar, dock and search box for Windows 11.
mod app;
mod appbar;
mod apps;
mod bar;
mod center;
mod cfg;
mod control;
mod dates;
mod dock;
mod edge;
mod find;
mod full;
mod gfx;
mod glass;
mod icons;
mod menu;
mod notes;
mod pace;
mod radio;
mod search;
mod switcher;
mod sys;
mod taskbar;
mod trace;
mod win;

use app::{App, app};
use std::{cell::Cell, rc::Rc};
use windows::{
    Win32::{
        Foundation::*,
        System::{Ole::OleInitialize, Threading::*},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::*,
};

const TICK: usize = 1;
const SETTLE: usize = 2;
const CATALOG: u32 = WM_APP + 1;
pub const REFRESH: u32 = WM_APP + 3;
pub const RADIOS: u32 = WM_APP + 4;
pub const NOTES: u32 = WM_APP + 5;
const COMMAND: u32 = WM_APP + 2; // sent by "mac-shell <command>"
const MAIN: PCWSTR = w!("mac-shell main");

/// Exit code that asks the guard for a fresh start.
const AGAIN: i32 = 3;
/// Exit code of a copy that found another one already running.
const ALREADY: i32 = 4;

pub fn restart() {
    unsafe { PostQuitMessage(AGAIN) }
}

pub fn toggle_search() {
    if let Some(s) = app().search.get() {
        let _ = s.toggle(false);
    }
}
pub fn show_apps() {
    if let Some(s) = app().search.get() {
        let _ = s.toggle(true);
    }
}

/// Registers the shortcuts from the settings. Another program may already own one of them.
fn bind_hotkeys(main: HWND) {
    let c = app().cfg();
    let mut note = String::new();
    for (n, key, normal) in [(1, "search.hotkey", "alt+space"), (2, "search.apps_hotkey", "alt+a")] {
        let want = c.s(key, normal);
        let ok = unsafe {
            let _ = UnregisterHotKey(Some(main), n);
            search::hotkey(&want).is_some_and(|(m, k)| RegisterHotKey(Some(main), n, m, k).is_ok())
        };
        note += &format!("{want}: {}\n", if ok { "ready" } else { "not available, pick another one in config.toml" });
    }
    let _ = std::fs::write(cfg::dir().join("hotkey.txt"), note);
}

/// A game or video took over the whole screen, or gave it back.
fn fullscreen(on: bool) {
    switcher::covered(on);
    let z = if on { HWND_BOTTOM } else { HWND_TOPMOST };
    if let Some(b) = app().bar.get() {
        unsafe {
            let _ = SetWindowPos(b.hwnd, Some(z), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
    if let Some(d) = app().dock.get() {
        d.cover(on);
    }
}

struct Main {
    hook: u32,
    explorer: u32,
    plugged: Cell<bool>,
}

fn refresh() {
    if let Some(b) = app().bar.get() {
        let _ = b.refresh();
    }
}
fn relayout() {
    if let Some(b) = app().bar.get() {
        let _ = b.layout();
    }
    if let Some(d) = app().dock.get() {
        let _ = d.layout();
    }
}

/// Reads the settings file again and rebuilds everything that depends on it.
pub fn apply_settings() {
    *app().cfg.borrow_mut() = Rc::new(cfg::Cfg::load());
    app().gfx.use_font(&app().cfg().s("look.font", "Inter"));
    bind_hotkeys(app().main);
    switcher::apply();
    relayout();
}

impl win::Win for Main {
    fn msg(&self, h: HWND, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        if !app::ready() {
            return None;
        }
        let a = app();
        let _t = trace::Span::new(match m {
            WM_TIMER if w.0 == TICK => "tick",
            WM_TIMER => "settle",
            _ => "other",
        });
        match m {
            // The dock is moving: look again as soon as it rests.
            WM_TIMER if a.dock.get().is_some_and(|d| d.moving()) => unsafe {
                SetTimer(Some(h), SETTLE, 120, None);
            },
            WM_TIMER if w.0 == TICK => {
                a.note_active(unsafe { GetForegroundWindow() });
                switcher::check();
                full::check();
                if cfg::stamp() != a.cfg().stamp {
                    apply_settings();
                }
                refresh();
                if let Some(c) = a.control.get() {
                    c.refresh();
                }
                if let Some(c) = a.center.get() {
                    c.refresh(false);
                }
                if taskbar::is_hidden_by_us() {
                    taskbar::keep_hidden();
                }
            }
            WM_DISPLAYCHANGE if unsafe { GetSystemMetrics(SM_CXSCREEN) != a.sw || GetSystemMetrics(SM_CYSCREEN) != a.sh } => restart(),
            WM_ENDSESSION if w.0 != 0 => taskbar::restore(), // Windows is shutting down
            WM_TIMER if w.0 == SETTLE => {
                unsafe {
                    let _ = KillTimer(Some(h), SETTLE);
                }
                // Store apps become active before their window is ready, so look again now.
                a.note_active(unsafe { GetForegroundWindow() });
                full::check();
                let look = (a.light(), sys::transparency());
                if a.look.replace(look) != look {
                    relayout(); // Windows switched between light and dark
                    if let Some(c) = a.control.get() {
                        c.refresh();
                    }
                    if let Some(c) = a.center.get() {
                        c.refresh(true);
                    }
                }
                refresh();
                if let Some(d) = a.dock.get() {
                    let _ = d.reload();
                    if taskbar::is_hidden_by_us() {
                        taskbar::keep_hidden();
                    }
                }
            }
            CATALOG => {
                let c = unsafe { Box::from_raw(l.0 as *mut apps::Catalog) };
                *a.catalog.borrow_mut() = Rc::new(*c);
                refresh();
                if let Some(d) = a.dock.get() {
                    let _ = d.reload();
                }
            }
            REFRESH => {
                refresh();
                if let Some(d) = a.dock.get() {
                    d.menu_closed();
                }
            }
            RADIOS => {
                let r = unsafe { Box::from_raw(l.0 as *mut radio::Radios) };
                if let Some(c) = a.control.get() {
                    c.radios(w.0, *r);
                }
            }
            NOTES => {
                let v = unsafe { Box::from_raw(l.0 as *mut notes::Answer) };
                if let Some(c) = a.center.get() {
                    c.notes(*v);
                }
            }
            WM_HOTKEY if w.0 == 2 => show_apps(),
            WM_HOTKEY => toggle_search(),
            switcher::KEY => switcher::key(w, l),
            WM_POWERBROADCAST => {
                let now = sys::battery().plugged;
                if self.plugged.replace(now) && !now {
                    a.power_drops.set(a.power_drops.get() + 1);
                }
                refresh();
            }
            WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_THEMECHANGED => {
                if let Some(b) = a.bar.get() {
                    b.pick_ink();
                }
                unsafe { SetTimer(Some(h), SETTLE, 300, None) };
            }
            COMMAND => match w.0 {
                0 => unsafe { PostQuitMessage(0) },
                1 => {
                    use bar::Zone::*;
                    let z = [Logo, App, Go, Window, Battery, Volume, Net];
                    if let (Some(b), Some(z)) = (a.bar.get(), z.get(l.0 as usize)) {
                        let _ = b.click(*z);
                    }
                }
                2 => a.menu().close(),
                3 => if let Some(d) = a.dock.get() { d.pretend(l.0) },
                4 => if let Some(d) = a.dock.get() { let _ = d.context(l.0 as usize); },
                5 => if let Some(d) = a.dock.get() { let _ = std::fs::write(cfg::dir().join("dock.txt"), d.describe()); },
                6 => toggle_search(),
                7 => show_apps(),
                17 => { let _ = std::fs::write(cfg::dir().join("switch.txt"), switcher::describe()); }
                18 => switcher::lose(),
                9 => restart(),
                10 => if let Some(d) = a.dock.get() { if l.0 >= 0 { d.scripted(l.0 as f32) } else { d.left_alone() } },
                11 => if let Some(d) = a.dock.get() { d.edge(l.0 != 0) },
                12 => dock::toggle_hiding(),
                13 => if let Some(b) = a.bar.get() { b.press(bar::Zone::Control); },
                20 => if let Some(b) = a.bar.get() { b.press(bar::Zone::Clock); },
                21 => {
                    let c = a.center.get().map_or("open=false\n".into(), |c| c.describe());
                    let _ = std::fs::write(cfg::dir().join("center.txt"), c + &a.bar.get().map_or(String::new(), |b| b.icon()));
                }
                14 => {
                    let c = a.control.get().map_or("open=false\n".into(), |c| c.describe());
                    let _ = std::fs::write(cfg::dir().join("control.txt"), c + &a.bar.get().map_or(String::new(), |b| b.icon()));
                }
                8 => if let Some(s) = a.search.get() { let _ = std::fs::write(cfg::dir().join("search.txt"), s.describe()); },
                _ => {}
            },
            _ if m == self.hook => {
                // A window opened, closed or came to the front.
                if matches!(w.0 & 0x7fff, 4) {
                    a.note_active(HWND(l.0 as *mut _));
                }
                unsafe { SetTimer(Some(h), SETTLE, 120, None) };
            }
            _ if m == self.explorer => relayout(), // Explorer restarted
            _ => return None,
        }
        Some(LRESULT(1))
    }
}

/// Reads the app list in the background so the bar appears at once.
fn load_catalog(main: HWND) {
    let main = main.0 as isize;
    std::thread::spawn(move || unsafe {
        let _ = OleInitialize(None);
        if let Ok(c) = apps::Catalog::read() {
            let p = Box::into_raw(Box::new(c));
            if PostMessageW(Some(HWND(main as *mut _)), CATALOG, WPARAM(0), LPARAM(p as isize)).is_err() {
                drop(Box::from_raw(p));
            }
        }
    });
}

fn run() -> Result<i32> {
    unsafe {
        OleInitialize(None)?;
        trace::init();
        let compose = glass::Compose::new()?;
        let main = win::create(MAIN, false)?;
        let m = Rc::new(Main {
            hook: RegisterWindowMessageW(w!("SHELLHOOK")),
            explorer: RegisterWindowMessageW(w!("TaskbarCreated")),
            plugged: Cell::new(sys::battery().plugged),
        });
        win::attach(main, m);
        let a = app::install(App {
            gfx: gfx::Gfx::new()?,
            compose,
            cfg: Rc::new(cfg::Cfg::load()).into(),
            scale: GetDpiForSystem() as f32 / 96.0,
            sw: GetSystemMetrics(SM_CXSCREEN),
            sh: GetSystemMetrics(SM_CYSCREEN),
            main,
            active: Default::default(),
            catalog: Default::default(),
            cpu: Default::default(),
            look: Default::default(),
            power_drops: Cell::new(0),
            menu: Default::default(),
            bar: Default::default(),
            dock: Default::default(),
            search: Default::default(),
            control: Default::default(),
            center: Default::default(),
        });
        a.gfx.use_font(&a.cfg().s("look.font", "Inter"));
        let _ = a.menu.set(menu::Menu::new(&a.compose)?);
        a.note_active(GetForegroundWindow());
        if a.cfg().b("bar.enabled", true) {
            let _ = a.bar.set(bar::Bar::new()?);
        }
        if a.cfg().b("dock.enabled", true) {
            let _ = a.dock.set(dock::Dock::new(&a.compose)?);
        }
        if a.cfg().b("search.enabled", true) {
            let _ = a.search.set(search::Search::new(&a.compose)?);
            bind_hotkeys(main);
        }
        a.look.set((a.light(), sys::transparency()));
        relayout();
        switcher::apply();
        let _ = RegisterShellHookWindow(main);
        load_catalog(main);
        SetTimer(Some(main), TICK, 2000, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        switcher::stop();
        if let Some(b) = a.bar.get() {
            appbar::release(b.hwnd);
        }
        if let Some(d) = a.dock.get() {
            appbar::release(d.hwnd);
        }
        taskbar::restore();
        trace::save();
        Ok(msg.wParam.0 as i32)
    }
}

/// Watches the real program. After a crash it brings the Windows taskbar back, then starts it again,
/// and gives up after three crashes within a minute.
fn guard() -> Result<()> {
    let mut crashes: Vec<std::time::Instant> = vec![];
    loop {
        let run = std::env::current_exe().and_then(|e| std::process::Command::new(e).env("MAC_SHELL_CHILD", "1").status());
        let code = run.map(|s| s.code());
        if matches!(code, Ok(Some(ALREADY))) {
            return Ok(()); // started twice: leave the running one and its hidden taskbar alone
        }
        taskbar::restore();
        match code {
            Ok(Some(0)) => return Ok(()),
            Ok(Some(AGAIN)) => continue,
            _ => {}
        }
        crashes.retain(|t| t.elapsed().as_secs() < 60);
        crashes.push(std::time::Instant::now());
        if crashes.len() >= 3 {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

fn main() -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let args: Vec<String> = std::env::args().skip(1).collect();
        if args.first().is_some_and(|a| a == "restore") {
            taskbar::restore(); // works even when nothing is running
            return Ok(());
        }
        if args.first().is_some_and(|a| a == "icons") {
            icons::serve(); // started by the running copy, see icons.rs
            return Ok(());
        }
        if let Some(c) = args.first() {
            // Talk to the copy that is already running.
            let n = match c.as_str() {
                "quit" => 0,
                "menu" => 1,
                "close" => 2,
                "dock-hover" => 3,
                "dock-menu" => 4,
                "dock-list" => 5,
                "search" => 6,
                "apps" => 7,
                "search-list" => 8,
                "restart" => 9,
                "switch-list" => 17,
                "switch-break" => 18,
                "dock-at" => 10,
                "dock-edge" => 11,
                "dock-hiding" => 12,
                "control" => 13,
                "control-list" => 14,
                "notifications" => 20,
                "notifications-list" => 21,
                _ => return Ok(()),
            };
            let arg = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(0isize);
            let Ok(h) = FindWindowW(w!("MacShellWindow"), MAIN) else { return Ok(()) };
            return PostMessageW(Some(h), COMMAND, WPARAM(n), LPARAM(arg));
        }
        if std::env::var_os("MAC_SHELL_CHILD").is_none() {
            return guard();
        }
        let _one = CreateMutexW(None, false, w!("mac-shell-single"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            std::process::exit(ALREADY);
        }
        std::process::exit(run()?)
    }
}



