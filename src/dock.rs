//! The dock: pinned and running apps on a sheet of glass.
use crate::{
    app::app,
    appbar,
    apps::{self, Entry},
    cfg,
    gfx::*,
    glass::Glass,
    icons::{self, APPS, BIN, Icons},
    menu::{At, Item},
    taskbar,
    win::*,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    f32::consts::PI,
    fs,
    rc::Rc,

};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::*,

        },
        System::SystemInformation::GetTickCount64,
        UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::*,
};
use windows_numerics::{Matrix3x2, Vector2};




const FRAME: usize = 1;

struct Tile {
    entry: Entry,
    pinned: bool,
    wins: Vec<HWND>,
}

pub struct Dock {
    pub hwnd: HWND,
    pub glass: Glass,
    surf: RefCell<Option<Surface>>,
    tiles: RefCell<Vec<Tile>>,
    icons: Icons,
    mouse: Cell<Option<f32>>, // last mouse position, also kept while the icons shrink back
    inside: Cell<bool>,
    grow: Cell<f32>,  // 0 = resting, 1 = fully magnified
    shown: Cell<f32>, // 1 = on screen, 0 = slid away
    boxes: RefCell<Vec<(f32, f32)>>,
    bounce: RefCell<HashMap<String, u64>>,
    last: Cell<u64>,
    covered: Cell<bool>, // a full-screen app is in front
}

struct Size {
    icon: f32,
    pad: f32,
    space: f32,
    mag: f32,
    gap: f32,
    label: f32,
}

impl Size {
    /// Sizes for a dock with this many icons. They shrink when there are too many to fit on the screen.
    fn of(n: usize) -> Self {
        let (c, s) = (app().cfg(), app().scale);
        let fits = app().sw as f32 * 0.96 / (n as f32 * 1.25 + 1.4);
        let icon = (c.n("dock.size", 40.0, 24.0, 96.0) * s).min(fits);
        Self {
            icon,
            pad: (icon * 0.31).round(),
            space: icon * 0.25,
            mag: c.n("dock.magnify", 1.5, 1.0, 2.2),
            gap: c.n("dock.gap", 6.0, 0.0, 40.0) * s,
            label: 34.0 * s,
        }
    }
    fn plate(&self) -> f32 {
        self.icon + 2.0 * self.pad
    }
    fn height(&self) -> f32 {
        self.icon * self.mag + 2.0 * self.pad + self.label + self.gap
    }
}

impl Dock {
    pub fn new(c: &crate::glass::Compose) -> Result<Rc<Self>> {
        let hwnd = create(w!("mac-shell dock"), false)?;
        let d = Rc::new(Self {
            hwnd,
            glass: Glass::new(c)?,
            surf: Default::default(),
            tiles: Default::default(),
            icons: Icons::new(hwnd),
            mouse: Cell::new(None),
            inside: Cell::new(false),
            grow: Cell::new(0.0),
            shown: Cell::new(1.0),
            boxes: Default::default(),
            bounce: Default::default(),
            last: Cell::new(0),
            covered: Cell::new(false),
        });
        attach(hwnd, d.clone());
        Ok(d)
    }

    fn size(&self) -> Size {
        Size::of(self.tiles.borrow().len())
    }

    fn autohide(&self) -> bool {
        app().cfg().b("dock.autohide", false)
    }

    pub fn layout(&self) -> Result<()> {
        let (a, z) = (app(), Size::of(0));
        if a.cfg().b("dock.hide_windows_taskbar", true) {
            taskbar::hide();
        } else {
            taskbar::restore();
        }
        if self.autohide() {
            appbar::release(self.hwnd);
        } else {
            appbar::reserve(self.hwnd, false, (z.plate() + z.gap).round() as i32, a.sw, a.sh);
        }
        self.shown.set(if self.autohide() { 0.0 } else { 1.0 });
        self.icons.clear();
        *self.surf.borrow_mut() = None; // made again by reload, in the right size
        self.glass.place(0, a.sh - z.height() as i32, a.sw, z.height().ceil() as i32, a.corner())?;
        a.tint(&self.glass, 0.55)?;
        self.reload()?;
        self.cover(self.covered.get());
        Ok(())
    }

    pub fn cover(&self, on: bool) {
        self.covered.set(on);
        self.glass.show(!on);
        unsafe {
            let _ = ShowWindow(self.hwnd, if on { SW_HIDE } else { SW_SHOWNOACTIVATE });
        }
        if !on {
            self.raise();
        }
    }

    fn raise(&self) {
        for h in [self.glass.hwnd, self.hwnd] {
            unsafe {
                let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }

    /// Rebuilds the list of apps: pinned ones first, then everything else that is open.
    pub fn reload(&self) -> Result<()> {
        let cat = app().catalog.borrow().clone();
        if cat.list.is_empty() {
            return Ok(()); // still reading the app list
        }
        let known = |id: &str, name: &str| cat.by_id(id).cloned().unwrap_or(Entry { name: name.into(), id: id.into(), target: String::new() });
        let mut v = vec![Tile { entry: known(APPS, "Apps"), pinned: true, wins: vec![] }];
        for id in pins() {
            if cat.by_id(&id).is_some() || id.contains(":\\") {
                v.push(Tile { entry: known(&id, &file_name(&id)), pinned: true, wins: vec![] });
            }
        }
        // Keep running apps in the order they first appeared.
        let old: Vec<String> = self.tiles.borrow().iter().filter(|t| !t.pinned).map(|t| t.entry.id.clone()).collect();
        let mut extra: Vec<Tile> = vec![];
        for h in apps::windows() {
            let Some(e) = cat.of_window(h) else { continue };
            match v.iter_mut().chain(extra.iter_mut()).find(|t| t.entry.id.eq_ignore_ascii_case(&e.id)) {
                Some(t) => t.wins.push(h),
                None => extra.push(Tile { entry: e, pinned: false, wins: vec![h] }),
            }
        }
        extra.sort_by_key(|t| old.iter().position(|o| *o == t.entry.id).unwrap_or(usize::MAX));
        v.extend(extra);
        v.push(Tile { entry: known(BIN, "Recycle Bin"), pinned: true, wins: vec![] });
        let z = Size::of(v.len());
        let px = (z.icon * z.mag).ceil() as i32;
        for t in &v {
            self.icons.want(&t.entry.id, px);
        }
        *self.tiles.borrow_mut() = v;
        self.fit()?;
        self.render()
    }

    /// Keeps the drawing surface only as wide as the dock can get, plus room for the labels.
    fn fit(&self) -> Result<()> {
        let (a, z) = (app(), self.size());
        let (_, l, r) = self.place(&Size { mag: 1.0, ..z });
        let w = ((r - l + 2.0 * (z.icon * (z.mag - 1.0) * 2.0 + 110.0 * a.scale)).ceil() as i32 + 1 & !1).min(a.sw);
        let h = Size::of(0).height().ceil() as i32;
        if self.surf.borrow().as_ref().is_none_or(|s| s.w != w || s.h != h) {
            *self.surf.borrow_mut() = Some(Surface::new(&a.gfx, self.hwnd, w, h)?);
            self.icons.new_surface();
        }
        Ok(())
    }

    /// Screen position of the left edge of the drawing surface.
    fn left(&self) -> f32 {
        self.surf.borrow().as_ref().map_or(0, |s| (app().sw - s.w) / 2) as f32
    }

    /// Tiles that start a new section: open apps that are not pinned, then the recycle bin.
    fn dividers(&self) -> Vec<usize> {
        let t = self.tiles.borrow();
        t.iter().position(|t| !t.pinned).into_iter().chain(t.len().checked_sub(1)).collect()
    }

    /// Icon positions for the current mouse position: (left, size) for every tile, then the glass edges.
    fn place(&self, z: &Size) -> (Vec<(f32, f32)>, f32, f32) {
        let n = self.tiles.borrow().len();
        let step = z.icon + z.space;
        let split = z.space * 2.0; // room for a divider
        let cuts = self.dividers();
        let total = n as f32 * step - z.space + split * cuts.len() as f32;
        let left = (app().sw as f32 - total) / 2.0;
        let base = |i: usize| left + i as f32 * step + split * cuts.iter().filter(|c| **c <= i).count() as f32;
        let g = self.grow.get();
        let Some(m) = self.mouse.get().filter(|_| g > 0.0 && z.mag > 1.0) else {
            return ((0..n).map(|i| (base(i), z.icon)).collect(), left - z.pad, left + total + z.pad);
        };
        let size = |i: usize| {
            let d = ((m - base(i) - z.icon / 2.0) / (z.icon * 2.9)).clamp(-1.0, 1.0);
            z.icon * (1.0 + (z.mag - 1.0) * g * (d * PI / 2.0).cos().powi(2))
        };
        // Lay the icons out from zero, then shift so the spot under the mouse stays under the mouse.
        let (mut x, mut out, mut under) = (0.0, vec![], None);
        for i in 0..n {
            if cuts.contains(&i) {
                x += split;
            }
            let s = size(i);
            let next = base(i) + z.icon + z.space;
            if under.is_none() && m < next {
                under = Some(x + (s + z.space) * ((m - base(i)) / step).clamp(0.0, 1.0));
            }
            out.push((x, s));
            x += s + z.space;
        }
        let wide = x - z.space;
        let off = under.map_or(left + total - wide, |u| m.clamp(left, left + total) - u);
        out.iter_mut().for_each(|t| t.0 += off);
        (out, off - z.pad, off + wide + z.pad)
    }

    fn render(&self) -> Result<()> {
        let (a, z) = (app(), self.size());
        let surf = self.surf.borrow();
        let Some(surf) = surf.as_ref() else { return Ok(()) };
        let tiles = self.tiles.borrow();
        if tiles.is_empty() {
            return Ok(());
        }
        let (pos, l, r) = self.place(&z);
        let cuts = self.dividers();
        let h = surf.h as f32;
        let x0 = ((a.sw - surf.w) / 2) as f32;
        let slide = (1.0 - self.shown.get()) * (z.plate() + z.gap + 4.0);
        let bottom = h - z.gap + slide;
        let top = bottom - z.plate();
        let radius = (z.icon * 0.225 + z.pad).max(a.corner()).min(z.plate() / 2.0);
        self.glass.shape(l, top, r - l, z.plate(), radius)?;
        let now = unsafe { GetTickCount64() };
        let light = a.light();
        let active = a.entry(a.active.get()).map(|e| e.id);
        surf.draw(|rt| unsafe {
            rt.SetTransform(&Matrix3x2::translation(l - x0, top));
            panel_edge(rt, r - l, z.plate(), radius, light)?;
            // Nearly invisible fill, so clicks between icons land on the dock.
            rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(0.0, 0.0, r - l, z.plate()), radiusX: radius, radiusY: radius }, &brush(rt, rgba(0.5, 0.5, 0.5, 0.012))?);
            rt.SetTransform(&Matrix3x2::translation(-x0, 0.0)); // from here on in screen positions
            let dot = brush(rt, a.ink(0.75))?;
            for (i, t) in tiles.iter().enumerate() {
                let (x, s) = pos[i];
                let lift = self.bounce.borrow().get(&t.entry.id).map_or(0.0, |b| {
                    let p = (now - b) as f32 / 1000.0;
                    if p < 1.4 { (p * PI / 0.47).sin().abs() * z.icon * 0.28 * (1.0 - p / 1.6) } else { 0.0 }
                });
                let y = bottom - z.pad - s - lift;
                self.icons.paint(rt, &t.entry.id, x, y, s, light)?;
                if !t.wins.is_empty() {
                    let front = active.as_ref() == Some(&t.entry.id);
                    let q = if front { 2.4 } else { 1.9 } * a.scale;
                    rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x + s / 2.0, Y: bottom - z.pad * 0.4 }, radiusX: q, radiusY: q }, &dot);
                }
                if cuts.contains(&i) {
                    let lx = (x - z.space * 1.5).round();
                    rt.FillRectangle(&rect(lx, top + z.pad * 1.6, lx + 1.0, bottom - z.pad * 1.6), &brush(rt, a.ink(0.22))?);
                }
            }
            if let (true, Some(i)) = (self.inside.get(), self.hit()) {
                let f = a.gfx.font(13.0 * a.scale, 500)?;
                let name = &tiles[i].entry.name;
                let w = text_width(&a.gfx, &f, name)? + 22.0 * a.scale;
                let (x, s) = pos[i];
                let cx = (x + s / 2.0).clamp(x0 + w / 2.0 + 4.0, (a.sw as f32 - x0 - w / 2.0 - 4.0).max(x0 + w / 2.0 + 4.0));
                let b = bottom - z.pad - s - 9.0 * a.scale;
                let rc = rect(cx - w / 2.0, b - 25.0 * a.scale, cx + w / 2.0, b);
                let (bg, fg) = if light { (rgba(0.96, 0.96, 0.98, 0.94), rgba(0.0, 0.0, 0.0, 0.88)) } else { (rgba(0.16, 0.16, 0.18, 0.94), rgba(1.0, 1.0, 1.0, 0.94)) };
                let rr = D2D1_ROUNDED_RECT { rect: rc, radiusX: 8.0 * a.scale, radiusY: 8.0 * a.scale };
                rt.FillRoundedRectangle(&rr, &brush(rt, bg)?);
                rt.DrawRoundedRectangle(&rr, &brush(rt, a.ink(0.18))?, 1.0, None);
                text(rt, &f, name, rc, &brush(rt, fg)?, Align::Center);
            }
            Ok(())
        })?;
        *self.boxes.borrow_mut() = pos;
        surf.present(x0 as i32, a.sh - surf.h, 255)
    }

    fn hit(&self) -> Option<usize> {
        let m = self.mouse.get()?;
        let sp = self.size().space / 2.0;
        self.boxes.borrow().iter().position(|b| m >= b.0 - sp && m < b.0 + b.1 + sp)
    }

    fn animate(&self) {
        unsafe {
            self.last.set(GetTickCount64());
            SetTimer(Some(self.hwnd), FRAME, 15, None);
        }
    }

    /// One animation step. The timer stops as soon as nothing moves, so an idle dock costs nothing.
    fn frame(&self) {
        let now = unsafe { GetTickCount64() };
        let dt = (now - self.last.replace(now)) as f32 / 130.0;
        let toward = |v: f32, t: f32| if v < t { (v + dt).min(t) } else { (v - dt).max(t) };
        let want = if self.inside.get() { 1.0 } else { 0.0 };
        self.grow.set(toward(self.grow.get(), want));
        let open = app().menu().open.get();
        let show = if !self.autohide() || self.inside.get() || open { 1.0 } else { 0.0 };
        self.shown.set(toward(self.shown.get(), show));
        self.bounce.borrow_mut().retain(|_, t| now - *t < 1400);
        if self.grow.get() == want && self.shown.get() == show && self.bounce.borrow().is_empty() {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), FRAME);
            }
            if want == 0.0 {
                self.mouse.set(None);
            }
        }
        let _ = self.render();
    }

    pub fn click(&self, i: usize) {
        let (id, wins) = match self.tiles.borrow().get(i) {
            Some(t) => (t.entry.id.clone(), t.wins.clone()),
            None => return,
        };
        let front = app().active.get();
        match wins.iter().position(|w| *w == front) {
            _ if id == APPS => crate::show_apps(),
            _ if id == BIN => apps::open("shell:RecycleBinFolder"),
            Some(_) if wins.len() == 1 => unsafe {
                let _ = ShowWindowAsync(front, if IsIconic(front).as_bool() { SW_RESTORE } else { SW_MINIMIZE });
            },
            Some(_) => apps::activate(wins[wins.len() - 1]), // go through the app's windows one by one
            None if !wins.is_empty() => apps::activate(wins[0]),
            None => {
                apps::open(&id);
                self.bounce.borrow_mut().insert(id, unsafe { GetTickCount64() });
                self.animate();
            }
        }
    }

    pub fn context(&self, i: usize) -> Result<()> {
        let (a, z) = (app(), self.size());
        let tiles = self.tiles.borrow();
        let Some(t) = tiles.get(i) else { return Ok(()) };
        let id = t.entry.id.clone();
        let mut v = vec![];
        for &h in t.wins.iter().take(8) {
            let mut b = [0u16; 128];
            let n = unsafe { GetWindowTextW(h, &mut b) } as usize;
            let title: String = String::from_utf16_lossy(&b[..n]).chars().take(46).collect();
            v.push(Item::new(&title, move || apps::activate(h)).check(h == a.active.get()));
        }
        if !v.is_empty() {
            v.push(Item::line());
        }
        if id == BIN {
            v.push(Item::new("Open", || apps::open("shell:RecycleBinFolder")));
        } else if id == APPS {
            v.push(Item::new("Applications Folder", || apps::open("shell:AppsFolder")));
            v.push(Item::new(if taskbar::is_hidden_by_us() { "Show Windows Taskbar" } else { "Hide Windows Taskbar" }, taskbar::toggle));
            v.push(Item::new("Dock Settings...", || apps::run("notepad.exe", &format!("\"{}\"", cfg::file().display()))));
        } else {
            let o = id.clone();
            v.push(Item::new(if t.wins.is_empty() { "Open" } else { "New Window" }, move || apps::open(&o)));
            let (p, on) = (id.clone(), t.pinned);
            v.push(Item::new("Keep in Dock", move || {
                pin(&p, !on);
                if let Some(d) = app().dock.get() {
                    let _ = d.reload();
                }
            }).check(on));
            if t.entry.target.contains(":\\") {
                let f = t.entry.target.clone();
                v.push(Item::new("Show in File Explorer", move || apps::run("explorer.exe", &format!("/select,\"{f}\""))));
            }
            if !t.wins.is_empty() {
                let w = t.wins.clone();
                v.push(Item::line());
                v.push(Item::new("Quit", move || {
                    for h in &w {
                        unsafe { let _ = PostMessageW(Some(*h), WM_CLOSE, WPARAM(0), LPARAM(0)); }
                    }
                }));
            }
        }
        drop(tiles);
        let (x, s) = self.boxes.borrow()[i];
        a.menu().show(At::Above((x + s / 2.0) as i32, a.sh - (z.gap + z.pad + s + 10.0 * a.scale) as i32), v)
    }

    /// Used by the tests: pretend the mouse is over icon `i`, or away when negative.
    pub fn pretend(&self, i: isize) {
        let b = self.boxes.borrow().get(i.max(0) as usize).copied();
        if i >= 0 { self.mouse.set(b.map(|b| b.0 + b.1 / 2.0)) }
        self.inside.set(i >= 0);
        self.animate();
    }

    pub fn describe(&self) -> String {
        self.tiles.borrow().iter().map(|t| format!("{} | {} | pinned={} | windows={}", t.entry.name, t.entry.id, t.pinned, t.wins.len())).collect::<Vec<_>>().join("\n")
    }
}

fn file_name(p: &str) -> String {
    std::path::Path::new(p).file_stem().map(|s| s.to_string_lossy().into()).unwrap_or_else(|| p.into())
}

fn pin_file() -> std::path::PathBuf {
    cfg::dir().join("pins.txt")
}

pub fn pins() -> Vec<String> {
    if let Ok(t) = fs::read_to_string(pin_file()) {
        return t.lines().map(|l| l.trim().trim_start_matches('\u{feff}')).filter(|l| !l.is_empty() && !l.starts_with('#')).map(Into::into).collect();
    }
    // First start: copy what is pinned to the Windows taskbar.
    let cat = app().catalog.borrow().clone();
    let mut v = vec!["Microsoft.Windows.Explorer".to_string()];
    let d = std::path::PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("Microsoft\\Internet Explorer\\Quick Launch\\User Pinned\\TaskBar");
    for f in fs::read_dir(d).into_iter().flatten().flatten() {
        let n = file_name(&f.path().to_string_lossy());
        if let Some(e) = cat.list.iter().find(|e| e.name.eq_ignore_ascii_case(&n)) {
            v.push(e.id.clone());
        }
    }
    for n in ["Microsoft Edge", "Terminal", "Settings"] {
        if let Some(e) = cat.list.iter().find(|e| e.name == n) {
            v.push(e.id.clone());
        }
    }
    let mut seen = std::collections::HashSet::new();
    v.retain(|i| seen.insert(i.to_lowercase()));
    save(&v);
    v
}

fn save(v: &[String]) {
    let _ = fs::create_dir_all(cfg::dir());
    let _ = fs::write(pin_file(), format!("# Apps kept in the dock, one per line, in order.\n{}\n", v.join("\n")));
}

fn pin(id: &str, on: bool) {
    let mut v = pins();
    v.retain(|p| !p.eq_ignore_ascii_case(id));
    if on {
        v.push(id.into());
    }
    save(&v);
}

impl Win for Dock {
    fn msg(&self, h: HWND, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        match m {
            WM_MOUSEMOVE => {
                self.mouse.set(Some(lo(l) as f32 + self.left()));
                if !self.inside.replace(true) {
                    unsafe {
                        let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 });
                    }
                    self.animate();
                } else if self.grow.get() == 1.0 {
                    let _ = self.render();
                }
            }
            WM_MOUSELEAVE => {
                self.inside.set(false);
                self.animate();
            }
            WM_TIMER if w.0 == FRAME => self.frame(),
            WM_LBUTTONUP => {
                self.mouse.set(Some(lo(l) as f32 + self.left()));
                if app().menu().open.get() {
                    app().menu().close();
                } else if let Some(i) = self.hit() {
                    self.click(i);
                }
            }
            WM_RBUTTONUP => {
                self.mouse.set(Some(lo(l) as f32 + self.left()));
                if let Some(i) = self.hit() {
                    let _ = self.context(i);
                }
            }
            icons::LOADED => {
                self.icons.loaded(l);
                let _ = self.render();
            }
            appbar::NOTIFY => {}
            _ => return None,
        }
        Some(LRESULT(0))
    }
}


