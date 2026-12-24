//! The menu bar at the top of the screen.
use crate::{
    app::app,
    appbar, apps,
    center::Center,
    control::Control,
    gfx::*,
    menu::{At, Item},
    sys::{self, Net},
    taskbar,
    win::*,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Direct2D::*, Dwm::*, Gdi::*},
        System::{Power::SetSuspendState, Shutdown::LockWorkStation},
        UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::*,
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Zone {
    Logo,
    App,
    Go,
    Window,
    Stats,
    Volume,
    Battery,
    Net,
    Search,
    Control,
    Clock,
}

impl Zone {
    fn has_menu(self) -> bool {
        !matches!(self, Zone::Search | Zone::Control | Zone::Clock)
    }
}

pub struct Bar {
    pub hwnd: HWND,
    surf: RefCell<Option<Surface>>,
    zones: RefCell<Vec<(f32, f32, Zone)>>,
    opened: Cell<Option<Zone>>, // whose menu is showing
    drawn: RefCell<String>,
    white: Cell<bool>,
    y: Cell<i32>,
}

impl Bar {
    pub fn new() -> Result<Rc<Self>> {
        let b = Rc::new(Self {
            hwnd: create(w!("mac-shell bar"), false)?,
            surf: Default::default(),
            zones: Default::default(),
            opened: Cell::new(None),
            drawn: Default::default(),
            white: Cell::new(true),
            y: Cell::new(0),
        });
        attach(b.hwnd, b.clone());
        Ok(b)
    }

    pub fn layout(&self) -> Result<()> {
        let a = app();
        let h = (a.cfg().n("bar.height", 28.0, 20.0, 60.0) * a.scale).round() as i32;
        let rc = appbar::reserve(self.hwnd, true, h, a.sw, a.sh);
        self.y.set(rc.top);
        *self.surf.borrow_mut() = Some(Surface::new(&a.gfx, self.hwnd, a.sw, h)?);
        self.pick_ink();
        self.drawn.borrow_mut().clear();
        self.refresh()?;
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
        Ok(())
    }

    /// White or black text, whichever is readable on the wallpaper behind the empty middle of the bar.
    pub fn pick_ink(&self) {
        let white = match app().cfg().s("bar.text", "auto").as_str() {
            "white" => true,
            "black" => false,
            _ => luma(app().sw * 2 / 5, self.y.get(), app().sw / 5, self.surf.borrow().as_ref().map_or(20, |s| s.h)) < 0.62,
        };
        self.white.set(white);
    }

    pub fn app_name(&self) -> String {
        let h = app().active.get();
        let alive = !h.is_invalid() && unsafe { IsWindow(Some(h)) }.as_bool();
        alive.then(|| app().entry(h)).flatten().map_or("Desktop".into(), |e| e.name)
    }

    pub fn refresh(&self) -> Result<()> {
        let a = app();
        let c = a.cfg();
        let name = self.app_name();
        let clock = sys::clock(&c.s("bar.clock_date", "ddd MMM d"), &c.s("bar.clock_time", "h:mm tt"));
        let (bat, net, vol) = (sys::battery(), sys::net(), sys::volume());
        let mut stats = String::new();
        if c.b("bar.show_cpu", false) {
            stats += &format!("CPU {}%", a.cpu.read());
        }
        if c.b("bar.show_ram", false) {
            stats += &format!("{}RAM {}%", if stats.is_empty() { "" } else { "   " }, sys::memory().0);
        }
        let marked = self.opened.get().filter(|_| a.bar_busy());
        // Only redraw when something visible changed.
        let key = format!("{name}|{clock}|{bat:?}|{net:?}|{vol:?}|{stats}|{marked:?}|{}", self.white.get());
        if *self.drawn.borrow() == key {
            return Ok(());
        }
        let s = a.scale;
        let surf = self.surf.borrow();
        let Some(surf) = surf.as_ref() else { return Ok(()) };
        let (w, h) = (surf.w as f32, surf.h as f32);
        let mut zones = vec![];
        surf.draw(|rt| {
            let v = if self.white.get() { 1.0 } else { 0.0 };
            let ink = brush(rt, rgba(v, v, v, 0.96))?;
            let faint = brush(rt, rgba(v, v, v, 0.45))?;
            let pill = brush(rt, rgba(v, v, v, 0.18))?;
            let shade = brush(rt, rgba(0.0, 0.0, 0.0, if self.white.get() { 0.10 } else { 0.012 }))?;
            unsafe { rt.FillRectangle(&rect(0.0, 0.0, w, h), &shade) };
            let plain = a.gfx.font(13.0 * s, 500)?;
            let bold = a.gfx.font(13.0 * s, 700)?;
            let sym = a.gfx.icon_font(14.5 * s)?;
            let hot = |z: Zone, l: f32, r: f32| {
                if marked == Some(z) {
                    unsafe {
                        rt.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT { rect: rect(l, 3.0 * s, r, h - 3.0 * s), radiusX: 6.0 * s, radiusY: 6.0 * s },
                            &pill,
                        )
                    }
                }
            };
            // left side
            let mut x = 10.0 * s;
            for (z, t, f) in [(Zone::Logo, "\u{2318}", &bold), (Zone::App, name.as_str(), &bold), (Zone::Go, "Go", &plain), (Zone::Window, "Window", &plain)] {
                let tw = text_width(&a.gfx, f, t)?.min(260.0 * s);
                let r = x + tw + 18.0 * s;
                hot(z, x, r);
                text(rt, f, t, rect(x + 9.0 * s, 0.0, r - 9.0 * s, h), &ink, Align::Left);
                zones.push((x, r, z));
                x = r;
            }
            // right side, from the edge inwards
            let mut x = w - 8.0 * s;
            let tw = text_width(&a.gfx, &plain, &clock)?;
            let l = x - tw - 16.0 * s;
            hot(Zone::Clock, l, x);
            text(rt, &plain, &clock, rect(l + 8.0 * s, 0.0, x, h), &ink, Align::Left);
            zones.push((l, x, Zone::Clock));
            x = l;
            let mut symbol = |z: Zone, g: &str, x: &mut f32, b: &ID2D1SolidColorBrush| {
                let l = *x - 32.0 * s;
                hot(z, l, *x);
                text(rt, &sym, g, rect(l, 0.0, *x, h), b, Align::Center);
                zones.push((l, *x, z));
                *x = l;
            };
            symbol(Zone::Control, "\u{E9E9}", &mut x, &ink);
            if c.b("search.enabled", true) {
                symbol(Zone::Search, "\u{E721}", &mut x, &ink);
            }
            match net {
                Net::Wifi => symbol(Zone::Net, "\u{E701}", &mut x, &ink),
                Net::Wired => symbol(Zone::Net, "\u{E839}", &mut x, &ink),
                Net::Off => symbol(Zone::Net, "\u{EB55}", &mut x, &faint),
            }
            if let Some((p, m)) = vol {
                let g = if m || p == 0 { "\u{E74F}" } else if p < 34 { "\u{E993}" } else if p < 67 { "\u{E994}" } else { "\u{E995}" };
                symbol(Zone::Volume, g, &mut x, &ink);
            }
            if bat.present {
                let pct = if c.b("bar.show_battery_percent", true) { format!("{}%", bat.pct) } else { String::new() };
                let tw = if pct.is_empty() { 0.0 } else { text_width(&a.gfx, &plain, &pct)? + 6.0 * s };
                let l = x - tw - 42.0 * s;
                hot(Zone::Battery, l, x);
                text(rt, &plain, &pct, rect(l + 8.0 * s, 0.0, x, h), &ink, Align::Left);
                draw_battery(rt, l + 8.0 * s + tw, h / 2.0, s, bat, &ink, &faint, self.white.get())?;
                zones.push((l, x, Zone::Battery));
                x = l;
            }
            if !stats.is_empty() {
                let l = x - text_width(&a.gfx, &plain, &stats)? - 18.0 * s;
                hot(Zone::Stats, l, x);
                text(rt, &plain, &stats, rect(l + 9.0 * s, 0.0, x, h), &ink, Align::Left);
                zones.push((l, x, Zone::Stats));
            }
            Ok(())
        })?;
        surf.present(0, self.y.get(), 255)?;
        *self.zones.borrow_mut() = zones;
        *self.drawn.borrow_mut() = key;
        Ok(())
    }

    fn zone_at(&self, x: i32) -> Option<Zone> {
        self.zones.borrow().iter().find(|z| (x as f32) >= z.0 && (x as f32) < z.1).map(|z| z.2)
    }

    /// Where the Control Center icon and the clock are, for the tests.
    pub fn icon(&self) -> String {
        let h = self.surf.borrow().as_ref().map_or(0, |s| s.h);
        let one = |z: &(f32, f32, Zone)| format!("{} {} {} {} {}\n", if z.2 == Zone::Control { "Icon" } else { "Clock" }, z.0 as i32, self.y.get(), z.1 as i32, self.y.get() + h);
        self.zones.borrow().iter().filter(|z| matches!(z.2, Zone::Control | Zone::Clock)).map(one).collect()
    }

    /// A click on a title: opens what belongs to it, or closes it when it was open.
    pub fn press(&self, z: Zone) {
        let was = self.opened.get().filter(|_| app().bar_busy());
        close_all();
        if was != Some(z) {
            let _ = self.click(z);
        }
    }

    pub fn click(&self, z: Zone) -> Result<()> {
        let a = app();
        let x = self.zones.borrow().iter().find(|i| i.2 == z).map_or(0.0, |i| i.0) as i32;
        let at = At::Below(x, self.y.get() + self.surf.borrow().as_ref().map_or(0, |s| s.h) + (4.0 * a.scale) as i32);
        let items = match z {
            Zone::Logo => logo_items(),
            Zone::App => app_items(&self.app_name()),
            Zone::Go => go_items(),
            Zone::Window => window_items(),
            Zone::Stats | Zone::Battery => power_items(),
            Zone::Net => vec![
                Item::info(match sys::net() { Net::Wifi => "Connected by Wi-Fi", Net::Wired => "Connected by cable or USB", Net::Off => "Not connected" }, ""),
                Item::line(),
                Item::new("Network Settings...", || apps::open("ms-settings:network")),
            ],
            Zone::Volume => volume_items(),
            Zone::Search => {
                crate::toggle_search();
                return Ok(());
            }
            Zone::Control => {
                let c = match a.control.get() {
                    Some(c) => c,
                    None => {
                        let c = Control::new(&a.compose)?;
                        a.control.get_or_init(|| c)
                    }
                };
                let At::Below(_, y) = at else { return Ok(()) };
                c.show(a.sw, y)?;
                self.opened.set(Some(z));
                return self.refresh();
            }
            Zone::Clock => {
                let c = match a.center.get() {
                    Some(c) => c,
                    None => {
                        let c = Center::new(&a.compose)?;
                        a.center.get_or_init(|| c)
                    }
                };
                let At::Below(_, y) = at else { return Ok(()) };
                c.show(y)?;
                self.opened.set(Some(z));
                return self.refresh();
            }
        };
        a.menu().show(at, items)?;
        self.opened.set(Some(z));
        self.refresh()
    }
}

fn close_all() {
    app().menu().close();
    if let Some(c) = app().control.get() {
        c.close();
    }
    if let Some(c) = app().center.get() {
        c.close();
    }
}

fn draw_battery(rt: &ID2D1RenderTarget, x: f32, cy: f32, s: f32, b: sys::Battery, ink: &ID2D1SolidColorBrush, faint: &ID2D1SolidColorBrush, white: bool) -> Result<()> {
    let (w, h) = (22.0 * s, 11.5 * s);
    let body = |i: f32, right: f32| D2D1_ROUNDED_RECT { rect: rect(x + i, cy - h / 2.0 + i, right - i, cy + h / 2.0 - i), radiusX: 3.6 * s - i, radiusY: 3.6 * s - i };
    unsafe {
        rt.DrawRoundedRectangle(&body(0.5, x + w), faint, 1.0 * s, None);
        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(x + w + 1.2 * s, cy - 2.0 * s, x + w + 2.8 * s, cy + 2.0 * s), radiusX: s, radiusY: s }, faint);
        let low = brush(rt, rgba(1.0, 0.27, 0.23, 1.0))?;
        let full = x + 2.0 * s + (w - 4.0 * s) * b.pct as f32 / 100.0;
        rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT { rect: rect(x + 2.0 * s, cy - h / 2.0 + 2.0 * s, full.max(x + 4.0 * s), cy + h / 2.0 - 2.0 * s), radiusX: 1.9 * s, radiusY: 1.9 * s },
            if b.pct <= 20 && !b.plugged { &low } else { ink },
        );
        if b.plugged {
            let v = if white { 0.0 } else { 1.0 };
            let f = app().gfx.icon_font(10.0 * s)?;
            text(rt, &f, "\u{E945}", rect(x, cy - h, x + w, cy + h), &brush(rt, rgba(v, v, v, 0.85))?, Align::Center);
        }
    }
    Ok(())
}

/// Average brightness (0 to 1) of a part of the screen.
fn luma(x: i32, y: i32, w: i32, h: i32) -> f32 {
    unsafe {
        let scr = GetDC(None);
        let dc = CreateCompatibleDC(Some(scr));
        let bmp = CreateCompatibleBitmap(scr, 8, 1);
        let old = SelectObject(dc, bmp.into());
        SetStretchBltMode(dc, HALFTONE);
        let _ = StretchBlt(dc, 0, 0, 8, 1, Some(scr), x, y, w, h, SRCCOPY);
        let mut sum = 0.0;
        for i in 0..8 {
            let c = GetPixel(dc, i, 0).0;
            sum += 0.299 * (c & 255) as f32 + 0.587 * ((c >> 8) & 255) as f32 + 0.114 * ((c >> 16) & 255) as f32;
        }
        SelectObject(dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, scr);
        sum / 8.0 / 255.0
    }
}

pub fn win_combo(key: u8) -> Result<()> {
    let k = |vk: u16, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } },
    };
    let seq = [k(VK_LWIN.0, false), k(key as u16, false), k(key as u16, true), k(VK_LWIN.0, true)];
    unsafe { SendInput(&seq, size_of::<INPUT>() as i32) };
    Ok(())
}

fn confirm(what: &str) -> bool {
    unsafe {
        MessageBoxW(None, PCWSTR(wide(&format!("{what} now? Save your work first.")).as_ptr()), w!("mac-shell"), MB_OKCANCEL | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_TOPMOST | MB_SETFOREGROUND) == IDOK
    }
}
fn shutdown(args: PCWSTR) {
    unsafe {
        ShellExecuteW(None, w!("open"), w!("shutdown.exe"), args, None, SW_HIDE);
    }
}

fn logo_items() -> Vec<Item> {
    vec![
        Item::new("About This PC", || apps::open("ms-settings:about")),
        Item::line(),
        Item::new("System Settings...", || apps::open("ms-settings:")),
        Item::new("App Store...", || apps::open("ms-windows-store:")),
        Item::new(crate::dock::hiding_label(), crate::dock::toggle_hiding),
        Item::new("Customize This Desktop...", || apps::run("notepad.exe", &format!("\"{}\"", crate::cfg::file().display()))),
        Item::line(),
        Item::new("Task Manager", || apps::run("taskmgr.exe", "")),
        // The Windows taskbar still holds the tray icons of other programs.
        Item::new(if taskbar::is_hidden_by_us() { "Show Windows Taskbar" } else { "Hide Windows Taskbar" }, taskbar::toggle),
        Item::line(),
        Item::new("Lock Screen", || unsafe { let _ = LockWorkStation(); }),
        Item::new("Sleep", || unsafe { let _ = SetSuspendState(false, false, false); }),
        Item::new("Restart...", || if confirm("Restart") { shutdown(w!("/r /t 0")) }),
        Item::new("Shut Down...", || if confirm("Shut down") { shutdown(w!("/s /t 0")) }),
        Item::line(),
        Item::new("Restart mac-shell", crate::restart),
        Item::new("Quit mac-shell", || unsafe { PostQuitMessage(0) }),
    ]
}

fn app_items(name: &str) -> Vec<Item> {
    let h = app().active.get();
    vec![
        Item::new(&format!("Hide {name}"), move || unsafe { let _ = ShowWindowAsync(h, SW_MINIMIZE); }),
        Item::new("Hide Others", move || {
            let mine = app().entry(h).map(|e| e.id);
            for o in apps::windows() {
                if app().entry(o).map(|e| e.id) != mine {
                    unsafe { let _ = ShowWindowAsync(o, SW_SHOWMINNOACTIVE); }
                }
            }
        }),
        Item::line(),
        Item::new(&format!("Close {name}"), move || unsafe { let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)); }).detail("Alt+F4"),
    ]
}

fn go_items() -> Vec<Item> {
    let mut v = vec![];
    for (n, p) in [("Home", "shell:Profile"), ("Desktop", "shell:Desktop"), ("Documents", "shell:Personal"), ("Downloads", "shell:Downloads"), ("Pictures", "shell:My Pictures")] {
        v.push(Item::new(n, move || apps::open(p)));
    }
    v.push(Item::line());
    v.push(Item::new("Applications", || apps::open("shell:AppsFolder")));
    v.push(Item::new("This PC", || apps::open("shell:MyComputerFolder")));
    v.push(Item::new("Recycle Bin", || apps::open("shell:RecycleBinFolder")));
    v
}

fn window_items() -> Vec<Item> {
    let h = app().active.get();
    let half = move |left: Option<bool>| move || tile(h, left);
    vec![
        Item::new("Minimize", move || unsafe { let _ = ShowWindowAsync(h, SW_MINIMIZE); }),
        Item::new("Zoom", move || unsafe { let _ = ShowWindowAsync(h, if IsZoomed(h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }); }),
        Item::line(),
        Item::new("Fill", half(None)),
        Item::new("Left Half", half(Some(true))),
        Item::new("Right Half", half(Some(false))),
    ]
}

/// Fits a window into the free area, half of it or all of it.
fn tile(h: HWND, left: Option<bool>) {
    unsafe {
        let (mut wa, mut outer, mut seen) = (RECT::default(), RECT::default(), RECT::default());
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut wa as *mut _ as *mut _), Default::default());
        let _ = ShowWindow(h, SW_RESTORE);
        let _ = GetWindowRect(h, &mut outer);
        let _ = DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut seen as *mut _ as *mut _, size_of::<RECT>() as u32);
        let mid = (wa.left + wa.right) / 2;
        match left {
            Some(true) => wa.right = mid,
            Some(false) => wa.left = mid,
            None => {}
        }
        // Windows adds invisible borders around most windows; undo them so edges line up.
        let (l, t, r, b) = (seen.left - outer.left, seen.top - outer.top, outer.right - seen.right, outer.bottom - seen.bottom);
        let _ = SetWindowPos(h, None, wa.left - l, wa.top - t, wa.right - wa.left + l + r, wa.bottom - wa.top + t + b, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
    }
}

fn power_items() -> Vec<Item> {
    let (b, (p, used, total)) = (sys::battery(), sys::memory());
    let mut v = vec![];
    if b.present {
        v.push(Item::info("Battery", &format!("{}%", b.pct)));
        v.push(Item::info("Power source", if b.plugged { "Charger" } else { "Battery" }));
        v.push(Item::info("Charger dropouts since start", &app().power_drops.get().to_string()));
        v.push(Item::line());
    }
    v.push(Item::info("Memory in use", &format!("{used:.1} of {total:.0} GB ({p}%)")));
    v.push(Item::line());
    v.push(Item::new("Battery Settings...", || apps::open("ms-settings:batterysaver")));
    v
}

fn volume_items() -> Vec<Item> {
    let (p, m) = sys::volume().unwrap_or_default();
    let mut v = vec![Item::info("Sound", &format!("{p}%")), Item::new("Mute", sys::toggle_mute).check(m), Item::line()];
    for n in [100, 75, 50, 25] {
        v.push(Item::new(&format!("{n}%"), move || sys::change_volume(n - sys::volume().map_or(0, |v| v.0 as i32))));
    }
    v.push(Item::line());
    v.push(Item::new("Sound Settings...", || apps::open("ms-settings:sound")));
    v
}

impl Win for Bar {
    fn msg(&self, _: HWND, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        match m {
            WM_MOUSEMOVE => {
                // With one menu open, moving to another title opens that one.
                if let Some(z) = self.zone_at(lo(l)).filter(|z| app().menu().open.get() && self.opened.get() != Some(*z) && z.has_menu()) {
                    let _ = self.click(z);
                }
            }
            WM_LBUTTONDOWN => {
                let z = self.zone_at(lo(l));
                if let Some(z) = z {
                    self.press(z);
                } else {
                    close_all();
                }
            }
            WM_MOUSEWHEEL => {
                sys::change_volume(if (w.0 >> 16) as i16 > 0 { 4 } else { -4 });
                let _ = self.refresh();
            }
            appbar::NOTIFY => match w.0 as u32 {
                ABN_FULLSCREENAPP => crate::fullscreen(l.0 != 0),
                ABN_POSCHANGED => {
                    let a = app();
                    let hh = self.surf.borrow().as_ref().map_or(0, |s| s.h);
                    self.y.set(appbar::reserve(self.hwnd, true, hh, a.sw, a.sh).top);
                }
                _ => {}
            },
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

