//! The dock: pinned and running apps on a sheet of glass.
use crate::{
    app::{App, app},
    appbar,
    apps::{self, Entry},
    cfg,
    edge::Edge,
    gfx::*,
    glass::Glass,
    icons::{self, APPS, BIN, Icons},
    menu::{At, Item},
    pace::Pace,
    taskbar, trace,
    win::*,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    f32::consts::PI,
    fs,
    rc::Rc,
    time::Instant,
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Direct2D::*,
        UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::*,
};
use windows_numerics::Vector2;

const STEP: u32 = WM_APP + 2; // the next screen refresh, see pace.rs
const LINGER: usize = 1;

struct Tile {
    entry: Entry,
    pinned: bool,
    wins: Vec<HWND>,
}

pub struct Dock {
    pub hwnd: HWND,
    pub glass: Glass,
    edge: Rc<Edge>,
    pace: Pace,
    surf: RefCell<Option<Surface>>,
    tiles: RefCell<Vec<Tile>>,
    pub icons: Icons,
    art: RefCell<Option<Art>>,
    aim: Cell<f32>,           // where the mouse really is
    mouse: Cell<Option<f32>>, // follows it smoothly, also kept while the icons shrink back
    inside: Cell<bool>,
    real: Cell<bool>,    // moved by a person, not by a test
    waking: Cell<bool>,  // the mouse rests at the bottom edge of the screen
    linger: Cell<bool>,  // stays a moment after the mouse left
    held: Cell<bool>,    // its own menu is open
    grow: Cell<f32>,     // 0 = resting, 1 = fully magnified
    shown: Cell<f32>,    // 1 = on screen, 0 = slid away
    visible: Cell<bool>, // the windows are on
    boxes: RefCell<Vec<(f32, f32)>>,
    bounce: RefCell<HashMap<String, Instant>>,
    last: Cell<Instant>,
    covered: Cell<bool>, // a full-screen app is in front
}

/// Everything besides the icons, drawn once.
struct Art {
    plate: Sprite,
    dot: Sprite,
    front: Sprite, // dot of the active app
    radius: f32,
    labels: HashMap<String, Sprite>,
}

/// Starts and ends slowly.
fn ease(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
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

/// Icons for the current mouse position, given as the position and how far the icons have grown (0 to 1).
/// Returns (left, size) for every icon, then the ends of the glass.
///
/// The dock works like a magnifying glass: every spot moves away from the mouse by an amount that depends only on its
/// own distance to it. So nothing can jump, whatever lies in between, and the spot under the mouse stays put.
fn spread(n: usize, cuts: &[usize], z: &Size, screen: f32, mouse: Option<(f32, f32)>) -> (Vec<(f32, f32)>, f32, f32) {
    let step = z.icon + z.space;
    let split = z.space * 2.0; // room for a divider
    let total = n as f32 * step - z.space + split * cuts.len() as f32;
    let left = (screen - total) / 2.0;
    let (m, grow) = mouse.map_or((0.0, 0.0), |(m, g)| (m, (z.mag - 1.0) * g));
    let reach = z.icon * 2.9;
    let near = |x: f32| ((x - m) / reach).clamp(-1.0, 1.0);
    let size = |x: f32| z.icon * (1.0 + grow * (near(x) * PI / 2.0).cos().powi(2));
    // The growth added up from the mouse to this spot (the integral of the line above).
    let moved = |x: f32| x + grow * reach * (near(x) / 2.0 + (near(x) * PI).sin() / (2.0 * PI));
    let icons = (0..n).map(|i| {
        let mid = left + i as f32 * step + split * cuts.iter().filter(|c| **c <= i).count() as f32 + z.icon / 2.0;
        let s = size(mid);
        (moved(mid) - s / 2.0, s)
    });
    (icons.collect(), moved(left - z.pad), moved(left + total + z.pad))
}

impl Dock {
    pub fn new(c: &crate::glass::Compose) -> Result<Rc<Self>> {
        let hwnd = create(w!("mac-shell dock"), false)?;
        let d = Rc::new(Self {
            hwnd,
            glass: Glass::new(c)?,
            edge: Edge::new()?,
            pace: Pace::new(hwnd, STEP),
            surf: Default::default(),
            tiles: Default::default(),
            icons: Icons::new(hwnd),
            art: Default::default(),
            aim: Default::default(),
            mouse: Default::default(),
            inside: Default::default(),
            real: Default::default(),
            waking: Default::default(),
            linger: Default::default(),
            held: Default::default(),
            grow: Default::default(),
            shown: Cell::new(1.0),
            visible: Default::default(),
            boxes: Default::default(),
            bounce: Default::default(),
            last: Cell::new(Instant::now()),
            covered: Default::default(),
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
        self.icons.renew();
        *self.art.borrow_mut() = None;
        *self.surf.borrow_mut() = None; // made again by reload, in the right size
        self.glass.place(0, a.sh - z.height() as i32, a.sw, z.height().ceil() as i32, a.corner())?;
        a.tint(&self.glass, 0.55)?;
        self.reload()?;
        self.cover(self.covered.get());
        self.stay(); // a dock that should hide now slides away in a moment
        self.animate();
        Ok(())
    }

    pub fn cover(&self, on: bool) {
        self.covered.set(on);
        let _ = self.edge.show(self.autohide() && !on);
        self.visible.set(false);
        self.appear();
    }

    /// Switches the windows on or off. A hidden dock costs nothing, not even its blur.
    fn appear(&self) {
        let on = !self.covered.get() && self.shown.get() > 0.0;
        if on == self.visible.replace(on) && on {
            return;
        }
        self.glass.show(on);
        unsafe {
            let _ = ShowWindow(self.hwnd, if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
            for h in [self.edge.hwnd, self.glass.hwnd, self.hwnd].into_iter().filter(|_| on) {
                let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }

    /// Keeps the dock for a moment after the mouse left, so a slip of the hand does not hide it.
    fn stay(&self) {
        if self.autohide() {
            self.linger.set(true);
            unsafe { SetTimer(Some(self.hwnd), LINGER, 350, None) };
        }
    }

    /// The mouse rests at the bottom edge of the screen, or left it.
    pub fn edge(&self, on: bool) {
        if self.waking.replace(on) != on {
            if !on {
                self.stay();
            }
            self.animate();
        }
    }

    pub fn menu_closed(&self) {
        if self.held.replace(false) {
            self.stay();
            self.animate();
        }
    }

    /// The mouse is at this screen position over the dock.
    pub fn moved(&self, x: f32) {
        self.aim.set(x);
        if self.grow.get() == 0.0 {
            self.mouse.set(Some(x));
        }
        self.inside.set(true);
        self.animate();
    }

    /// Used by tools/test-smooth.ps1: a mouse position that does not come from the real mouse.
    pub fn scripted(&self, x: f32) {
        trace::note("sweep", Instant::now(), x);
        self.real.set(false);
        self.moved(x);
    }

    /// Slow work can wait while this is true, so the movement stays smooth.
    pub fn moving(&self) -> bool {
        self.pace.on()
    }

    pub fn left_alone(&self) {
        self.inside.set(false);
        self.real.set(false);
        self.stay();
        self.animate();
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

    /// Where everything is right now, see `spread`.
    fn place(&self, z: &Size) -> (Vec<(f32, f32)>, f32, f32) {
        let g = ease(self.grow.get());
        spread(self.tiles.borrow().len(), &self.dividers(), z, app().sw as f32, self.mouse.get().filter(|_| g > 0.0 && z.mag > 1.0).map(|m| (m, g)))
    }

    fn render(&self) -> Result<()> {
        let t = Instant::now();
        let r = self.paint();
        trace::note("frame", t, self.mouse.get().unwrap_or(-1.0));
        r
    }

    fn art(&self, z: &Size, w: f32, light: bool) -> Result<Art> {
        let a = app();
        let radius = (z.icon * 0.225 + z.pad).max(a.corner()).min(z.plate() / 2.0);
        let dot = |q: f32| {
            let n = (q * 2.0).ceil() + 2.0;
            a.gfx.sprite(n as i32, n as i32, |rt| unsafe {
                rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: n / 2.0, Y: n / 2.0 }, radiusX: q, radiusY: q }, &brush(rt, App::ink_on(light, 0.75))?);
                Ok(())
            })
        };
        let (w, h) = (w.ceil(), z.plate());
        Ok(Art {
            plate: a.gfx.sprite(w as i32, h as i32, |rt| panel_edge(rt, w, h, radius, light))?,
            dot: dot(1.9 * a.scale)?,
            front: dot(2.4 * a.scale)?,
            radius,
            labels: HashMap::new(),
        })
    }

    fn label(&self, name: &str, light: bool) -> Result<Sprite> {
        let a = app();
        let f = a.gfx.font(13.0 * a.scale, 500)?;
        let (w, h) = ((text_width(&a.gfx, &f, name)? + 22.0 * a.scale).ceil(), (25.0 * a.scale).round());
        a.gfx.sprite(w as i32, h as i32, |rt| unsafe {
            let (bg, fg) = if light { (rgba(0.96, 0.96, 0.98, 0.94), rgba(0.0, 0.0, 0.0, 0.88)) } else { (rgba(0.16, 0.16, 0.18, 0.94), rgba(1.0, 1.0, 1.0, 0.94)) };
            let rr = D2D1_ROUNDED_RECT { rect: rect(0.5, 0.5, w - 0.5, h - 0.5), radiusX: 8.0 * a.scale, radiusY: 8.0 * a.scale };
            rt.FillRoundedRectangle(&rr, &brush(rt, bg)?);
            rt.DrawRoundedRectangle(&rr, &brush(rt, App::ink_on(light, 0.18))?, 1.0, None);
            text(rt, &f, name, rect(0.0, 0.0, w, h), &brush(rt, fg)?, Align::Center);
            Ok(())
        })
    }

    /// Puts finished pictures in their places. No shape or text is drawn here, which keeps a frame short.
    fn paint(&self) -> Result<()> {
        let t0 = Instant::now();
        let (a, z) = (app(), self.size());
        let surf = self.surf.borrow();
        let Some(surf) = surf.as_ref() else { return Ok(()) };
        let tiles = self.tiles.borrow();
        if tiles.is_empty() {
            return Ok(());
        }
        let (pos, l, r) = self.place(&z);
        let shown = ease(self.shown.get());
        if shown == 0.0 {
            *self.boxes.borrow_mut() = pos;
            return Ok(());
        }
        let light = a.light();
        let mut art = self.art.borrow_mut();
        if art.is_none() {
            *art = Some(self.art(&z, r - l, light)?);
        }
        let art = art.as_mut().expect("just made");
        let x0 = ((a.sw - surf.w) / 2) as f32;
        let slide = (1.0 - shown) * (z.plate() + z.gap + 48.0 * a.scale); // far enough to take the shadow along
        let bottom = surf.h as f32 - z.gap + slide;
        let top = bottom - z.plate();
        let t = Instant::now();
        self.glass.shape(l, top, r - l, z.plate(), art.radius)?;
        trace::note("glass", t, 0.0);
        let to = surf.canvas();
        to.clear();
        // Windows only sends the mouse to pixels that are not fully clear, so the whole area gets a hint of grey.
        // The gap below is part of it: the very edge of the screen works too.
        to.set((l - x0) as i32, top as i32, (r - x0) as i32, surf.h, pixel(rgba(0.5, 0.5, 0.5, 0.012)));
        // The plate keeps its corners and only stretches in between.
        let (w, pw, cap) = (r - l, art.plate.width(), art.radius + 2.0);
        to.stretch(&art.plate, l - x0, top, w, art.plate.height(), |d| if d < cap { d } else if d > w - cap { pw - (w - d) } else { cap + (d - cap) * (pw - 2.0 * cap) / (w - 2.0 * cap) });
        let cuts = self.dividers();
        for (i, t) in tiles.iter().enumerate() {
            let (x, s) = pos[i];
            let lift = self.bounce.borrow().get(&t.entry.id).map_or(0.0, |b| {
                let p = b.elapsed().as_secs_f32();
                if p < 1.4 { (p * PI / 0.47).sin().abs() * z.icon * 0.28 * (1.0 - p / 1.6) } else { 0.0 }
            });
            self.icons.paint(&to, &t.entry.id, x - x0, bottom - z.pad - s - lift, s);
            if !t.wins.is_empty() {
                let d = if t.wins.contains(&a.active.get()) { &art.front } else { &art.dot };
                let n = d.width();
                to.put(d, x - x0 + (s - n) / 2.0, bottom - z.pad * 0.4 - n / 2.0, n, n);
            }
            if cuts.contains(&i) {
                let lx = (if i > 0 { (pos[i - 1].0 + pos[i - 1].1 + x) / 2.0 } else { x }) - x0 - 0.5;
                for (c, part) in [(lx.floor(), 1.0 - lx.fract()), (lx.floor() + 1.0, lx.fract())] {
                    to.fill(c as i32, (top + z.pad * 1.6) as i32, c as i32 + 1, (bottom - z.pad * 1.6) as i32, pixel(App::ink_on(light, 0.22 * part)));
                }
            }
        }
        trace::note("last icon", t0, pos[pos.len() - 1].0);
        *self.boxes.borrow_mut() = pos;
        if let (true, Some(i)) = (self.inside.get(), self.hit()) {
            let name = &tiles[i].entry.name;
            if !art.labels.contains_key(name) {
                let s = self.label(name, light)?;
                art.labels.insert(name.clone(), s);
            }
            let (s, b) = (&art.labels[name], self.boxes.borrow()[i]);
            let (w, h) = (s.width(), s.height());
            let x = (b.0 + b.1 / 2.0 - x0 - w / 2.0).clamp(4.0, (surf.w as f32 - w - 4.0).max(4.0));
            to.put(s, x.round(), (bottom - z.pad - b.1 - 9.0 * a.scale - h).round(), w, h);
        }
        let t = Instant::now();
        let r = surf.present(x0 as i32, a.sh - surf.h, 255);
        trace::note("present", t, 0.0);
        r
    }

    /// The icon at the mouse. Icons share the gap between them, the space around a divider belongs to none.
    fn hit(&self) -> Option<usize> {
        let (m, b, cuts) = (self.aim.get(), self.boxes.borrow(), self.dividers());
        let sp = self.size().space / 2.0;
        (0..b.len()).find(|&i| {
            let l = if i == 0 || cuts.contains(&i) { b[i].0 - sp } else { (b[i - 1].0 + b[i - 1].1 + b[i].0) / 2.0 };
            let end = b[i].0 + b[i].1;
            let r = if i + 1 == b.len() || cuts.contains(&(i + 1)) { end + sp } else { (end + b[i + 1].0) / 2.0 };
            m >= l && m < r
        })
    }

    fn animate(&self) {
        if !self.pace.set(true) {
            self.last.set(Instant::now());
        }
    }

    /// One animation step. The ticks stop as soon as nothing moves, so an idle dock costs nothing.
    fn step(&self) {
        let now = Instant::now();
        let ms = ((now - self.last.replace(now)).as_secs_f32() * 1000.0).min(40.0);
        let toward = |v: f32, t: f32, time: f32| if v < t { (v + ms / time).min(t) } else { (v - ms / time).max(t) };
        let inside = self.inside.get();
        let mut p = POINT::default();
        if inside && self.real.get() && unsafe { GetCursorPos(&mut p) }.is_ok() && p.y >= app().sh - self.surf.borrow().as_ref().map_or(0, |s| s.h) {
            self.aim.set(p.x as f32); // newer than the last mouse message
        }
        // The mouse reports less often than the screen refreshes. Following it softly hides that.
        let x = self.mouse.get().map(|m| {
            let left = (self.aim.get() - m) * (-ms / 14.0).exp();
            if left.abs() < 0.1 { self.aim.get() } else { self.aim.get() - left }
        });
        self.mouse.set(x);
        let want = if inside { 1.0 } else { 0.0 };
        self.grow.set(toward(self.grow.get(), want, 150.0));
        let show = if !self.autohide() || inside || self.waking.get() || self.linger.get() || self.held.get() { 1.0 } else { 0.0 };
        self.shown.set(toward(self.shown.get(), show, 230.0));
        self.bounce.borrow_mut().retain(|_, t| t.elapsed().as_millis() < 1400);
        let still = x.is_none_or(|x| x == self.aim.get()) && self.grow.get() == want && self.shown.get() == show && self.bounce.borrow().is_empty();
        if still {
            self.pace.set(false);
            if want == 0.0 {
                self.mouse.set(None);
            }
        }
        let _ = self.render();
        self.appear();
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
                self.bounce.borrow_mut().insert(id, Instant::now());
                self.animate();
            }
        }
    }

    /// The menu of the dock itself, for the empty space between icons.
    fn own_menu(&self) -> Result<()> {
        let (a, z) = (app(), self.size());
        self.held.set(true);
        let y = a.sh - (z.gap + z.plate() + 8.0 * a.scale) as i32;
        a.menu().show(At::Above(self.aim.get() as i32, y), vec![Item::new(hiding_label(), toggle_hiding), Item::line(), Item::new("Dock Settings...", edit_settings)])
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
            v.push(Item::new(hiding_label(), toggle_hiding));
            v.push(Item::new("Dock Settings...", edit_settings));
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
        self.held.set(true);
        a.menu().show(At::Above((x + s / 2.0) as i32, a.sh - (z.gap + z.pad + s + 10.0 * a.scale) as i32), v)
    }

    /// Used by the tests: pretend the mouse is over icon `i`, or away when negative.
    pub fn pretend(&self, i: isize) {
        let b = self.boxes.borrow().get(i.max(0) as usize).copied();
        match b.filter(|_| i >= 0) {
            Some(b) => self.moved(b.0 + b.1 / 2.0),
            None => self.left_alone(),
        }
    }

    pub fn describe(&self) -> String {
        self.tiles.borrow().iter().map(|t| format!("{} | {} | pinned={} | windows={}", t.entry.name, t.entry.id, t.pinned, t.wins.len())).collect::<Vec<_>>().join("\n")
    }
}

pub fn hiding_label() -> &'static str {
    if app().cfg().b("dock.autohide", false) { "Turn Dock Hiding Off" } else { "Turn Dock Hiding On" }
}

/// Switches hiding on or off in the user's settings file.
pub fn toggle_hiding() {
    let on = !app().cfg().b("dock.autohide", false);
    if cfg::set("dock", "autohide", if on { "true" } else { "false" }).is_ok() {
        crate::apply_settings();
    }
}

fn edit_settings() {
    apps::run("notepad.exe", &format!("\"{}\"", cfg::file().display()));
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
                if !self.inside.get() {
                    unsafe {
                        let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 });
                    }
                }
                self.real.set(true);
                self.moved(lo(l) as f32 + self.left());
            }
            WM_MOUSELEAVE => self.left_alone(),
            STEP => {
                self.step();
                self.pace.done();
            }
            WM_TIMER if w.0 == LINGER => {
                unsafe {
                    let _ = KillTimer(Some(h), LINGER);
                }
                self.linger.set(false);
                self.animate();
            }
            WM_LBUTTONUP => {
                self.aim.set(lo(l) as f32 + self.left());
                if app().menu().open.get() {
                    app().menu().close();
                } else if let Some(i) = self.hit() {
                    self.click(i);
                }
            }
            WM_RBUTTONUP => {
                self.aim.set(lo(l) as f32 + self.left());
                let _ = match self.hit() {
                    Some(i) => self.context(i),
                    None => self.own_menu(),
                };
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Moves the mouse over the whole dock in tiny steps. Every icon and both ends have to glide: never further
    /// than the mouse itself, and never back and forth, or the dock looks as if it shakes.
    #[test]
    fn icons_glide_without_shaking() {
        let z = Size { icon: 50.0, pad: 16.0, space: 12.5, mag: 1.5, gap: 7.5, label: 42.5 };
        let mut worst = (0.0f32, 0.0, 0);
        let mut turns = 0;
        for (n, cuts) in [(14, vec![11, 13]), (12, vec![11]), (3, vec![2])] {
            let at = |m: f32| {
                let (t, l, r) = spread(n, &cuts, &z, 1920.0, Some((m, 1.0)));
                t.iter().map(|t| t.0 + t.1 / 2.0).chain([l, r]).collect::<Vec<_>>()
            };
            let (_, l, r) = spread(n, &cuts, &z, 1920.0, None);
            let step = 0.25;
            let mut old = at(l - 20.0);
            for k in 1..((r - l + 40.0) / step) as usize {
                let m = l - 20.0 + k as f32 * step;
                let new = at(m);
                for (i, (a, b)) in old.iter().zip(&new).enumerate() {
                    if (b - a).abs() > worst.0 {
                        worst = ((b - a).abs(), m, i);
                    }
                    turns += (b - a > 0.02) as u32; // mouse to the right, icons to the left
                }
                old = new;
            }
        }
        // At rest the icons stand in line, and a grown icon stays centred under the mouse.
        let (t, l, r) = spread(14, &[11, 13], &z, 1920.0, None);
        assert!((l + r - 1920.0).abs() < 0.01 && t.iter().all(|t| t.1 == 50.0) && (t[1].0 - t[0].0 - 62.5).abs() < 0.01 && (t[13].0 - t[12].0 - 87.5).abs() < 0.01);
        let (g, _, _) = spread(14, &[11, 13], &z, 1920.0, Some((t[13].0 + 25.0, 1.0)));
        assert!((g[13].1 - 75.0).abs() < 0.01 && (g[13].0 - t[13].0 + 12.5).abs() < 0.01);
        assert!(g.windows(2).all(|w| w[1].0 > w[0].0 + w[0].1 + 10.0), "icons may not touch");
        assert!(worst.0 <= 0.25 && turns == 0, "for a mouse step of 0.25 pixels, icon {} jumps {:.1} pixels at x={:.0}; {turns} moves in the wrong direction", worst.2, worst.0, worst.1);
    }
}
