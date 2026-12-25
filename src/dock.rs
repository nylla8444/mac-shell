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
        System::SystemServices::MK_LBUTTON,
        UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::*,
};
use windows_numerics::Vector2;

const STEP: u32 = WM_APP + 2; // the next screen refresh, see pace.rs
const LINGER: usize = 1;
const ESCAPE: i32 = 1; // the Escape key, ours only while an icon is dragged

#[derive(Clone)]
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
    row: RefCell<Vec<Spot>>, // where the icons rest, then the dividers and ends, see `rest`
    drag: RefCell<Option<Drag>>,
    high: Cell<f32>,                // where the mouse really is, from the top of the screen
    spent: Cell<bool>,              // the button is still down after a cancelled drag, so its release is no click
    ghost: HWND,                    // shows the lifted icon, because the window of the dock is not high enough
    lift: RefCell<Option<Surface>>, // its pixels, only there during a drag
}

/// An icon the mouse button went down on.
struct Drag {
    id: String,
    phase: Phase,
    down: (f32, f32),    // where the button went down on the screen
    hold: (f32, f32),    // from the mouse to the middle of the icon
    off: f32,            // the same from left to right, for a dock without magnification
    at: (f32, f32, f32), // middle and size of the lifted icon
    far: bool,           // high above the dock
    to: Land,
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Down,      // not moved far enough yet, so it can still be a click
    Held,      // follows the mouse
    Back(f32), // let go: the rest of the way to its place, from 1 to 0
}

/// Where a dragged icon lands when it is let go.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Land {
    Pin(usize), // among the pinned ones, 0 is right after Apps
    Home,       // back to where it was
    Gone,       // no longer pinned
}

/// A place that glides: it starts and stops softly, however many frames the screen shows per second.
#[derive(Clone, Copy, Default)]
struct Spot {
    x: f32,
    v: f32, // pixels per millisecond
}

impl Spot {
    /// Moves on for `ms`, like a spring that is damped just enough not to swing. Returns whether it has arrived.
    fn glide(&mut self, to: f32, ms: f32) -> bool {
        let k = 1.0 / 45.0;
        let (d, fade) = (self.x - to, (-k * ms).exp());
        let push = self.v + d * k;
        *self = Self { x: to + (d + push * ms) * fade, v: (self.v - push * k * ms) * fade };
        let there = (self.x - to).abs() < 0.1 && self.v.abs() < 0.005;
        if there {
            *self = Self { x: to, v: 0.0 };
        }
        there
    }
}

/// Follows the mouse softly. It reports less often than the screen refreshes, and this hides that.
fn follow(v: f32, to: f32, ms: f32) -> f32 {
    let left = (to - v) * (-ms / 14.0).exp();
    if left.abs() < 0.1 { to } else { to - left }
}

/// Everything besides the icons, drawn once.
struct Art {
    plate: Sprite,
    dot: Sprite,
    front: Sprite, // dot of the active app
    radius: f32,
    labels: HashMap<String, Sprite>,
}

impl Art {
    /// A name on a small plate. Drawn when it is first needed, then kept.
    fn label(&mut self, name: &str, light: bool) -> Result<&Sprite> {
        if !self.labels.contains_key(name) {
            self.labels.insert(name.into(), Self::draw_label(name, light)?);
        }
        Ok(&self.labels[name])
    }

    fn draw_label(name: &str, light: bool) -> Result<Sprite> {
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
    /// Size of an icon while it is dragged.
    fn lifted(&self) -> f32 {
        self.icon * self.mag.max(1.15)
    }
    /// The middle of an icon of this size in the dock, from the top of the screen.
    fn middle(&self, size: f32) -> f32 {
        app().sh as f32 - self.gap - self.pad - size / 2.0
    }
}

/// The dock at rest: the middle of every icon, then both dividers and both ends of the glass.
/// The first divider comes after `p` icons, the second before the last icon. Without anything in between they are one.
fn rest(n: usize, p: usize, z: &Size, screen: f32) -> Vec<f32> {
    let (step, split) = (z.icon + z.space, z.space * 2.0); // `split` is the room for a divider
    let two = p + 1 < n;
    let total = n as f32 * step - z.space + if two { 2.0 * split } else { split };
    let left = (screen - total) / 2.0;
    let mid = |i: usize| left + i as f32 * step + z.icon / 2.0 + split * ((i >= p) as i32 + (two && i + 1 == n) as i32) as f32;
    let cut = |i: usize| mid(i) - (z.icon + z.space + split) / 2.0;
    (0..n).map(mid).chain([cut(p), cut(n - 1), left - z.pad, left + total + z.pad]).collect()
}

/// The places of `rest` for the current mouse position, given as the position and how far the icons have grown (0 to 1).
/// Returns (left, size) for every icon, then the dividers and ends.
///
/// The dock works like a magnifying glass: every spot moves away from the mouse by an amount that depends only on its
/// own distance to it. So nothing can jump, whatever lies in between, and the spot under the mouse stays put.
fn spread(at: &[f32], z: &Size, mouse: Option<(f32, f32)>) -> (Vec<(f32, f32)>, [f32; 4]) {
    let (m, grow) = mouse.map_or((0.0, 0.0), |(m, g)| (m, (z.mag - 1.0) * g));
    let reach = z.icon * 2.9;
    let near = |x: f32| ((x - m) / reach).clamp(-1.0, 1.0);
    let size = |x: f32| z.icon * (1.0 + grow * (near(x) * PI / 2.0).cos().powi(2));
    // The growth added up from the mouse to this spot (the integral of the line above).
    let moved = |x: f32| x + grow * reach * (near(x) / 2.0 + (near(x) * PI).sin() / (2.0 * PI));
    let n = at.len() - 4;
    (at[..n].iter().map(|&x| (moved(x) - size(x) / 2.0, size(x))).collect(), std::array::from_fn(|i| moved(at[n + i])))
}

/// Where icon `i` lands when its middle is held at `x`, for a dock at rest. `p` icons come before the first divider.
fn land(x: f32, far: bool, i: usize, was: Land, home: &[f32], p: usize, z: &Size) -> Land {
    let pinned = i < p;
    // Once a place is chosen it takes a bit more to leave it, so a trembling hand moves nothing.
    let sticky = if was == Land::Home { 0.0 } else { z.space };
    if far || !pinned && x > home[home.len() - 4] + sticky {
        return if far && pinned { Land::Gone } else { Land::Home };
    }
    let last = p - 1 - pinned as usize;
    let k = (x - home[0]) / (z.icon + z.space) - 1.0;
    match was {
        Land::Pin(o) if (k - o as f32).abs() < 0.6 => Land::Pin(o.min(last)),
        _ => Land::Pin((k.round().max(0.0) as usize).min(last)),
    }
}

/// The new order of `n` icons when icon `i` lands, as their old numbers, and how many now come before the first divider.
/// A removed icon is left out, or becomes the last of the open apps when its app is `open`. Apps and the bin never move.
fn order(n: usize, p: usize, i: usize, to: Land, open: bool) -> (Vec<usize>, usize) {
    let mut v: Vec<usize> = (0..n).collect();
    if to == Land::Home || i == 0 || i + 1 >= n {
        return (v, p);
    }
    v.remove(i);
    let mut p = p - (i < p) as usize;
    if let Land::Pin(k) = to {
        v.insert((k + 1).min(p), i);
        p += 1;
    } else if open {
        v.insert(n - 2, i);
    }
    (v, p)
}

/// The places of `rest` while icon `i` is in the air: a gap is open where it would land. A removed one stays at `now`.
fn parted(n: usize, p: usize, i: usize, to: Land, now: f32, z: &Size, screen: f32) -> Vec<f32> {
    let (new, p) = order(n, p, i, to, false);
    let r = rest(new.len(), p, z, screen);
    let mut v = vec![now; n];
    new.iter().zip(&r).for_each(|(&o, x)| v[o] = *x);
    v.extend(&r[new.len()..]);
    v
}

impl Dock {
    pub fn new(c: &crate::glass::Compose) -> Result<Rc<Self>> {
        let hwnd = create(w!("mac-shell dock"), false)?;
        let ghost = create(w!("mac-shell lifted icon"), false)?;
        unsafe { SetWindowLongPtrW(ghost, GWL_EXSTYLE, GetWindowLongPtrW(ghost, GWL_EXSTYLE) | WS_EX_TRANSPARENT.0 as isize) }; // the mouse goes through it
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
            high: Default::default(),
            row: Default::default(),
            drag: Default::default(),
            spent: Default::default(),
            ghost,
            lift: Default::default(),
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
        self.stop();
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
        if on {
            self.stop();
        }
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
            let twice = v.iter().any(|t| t.entry.id.eq_ignore_ascii_case(&id));
            if !twice && (cat.by_id(&id).is_some() || id.contains(":\\")) {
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
        self.take(v);
        self.fit()?;
        self.render()
    }

    /// Shows this list of icons. During a drag they glide to their new places.
    fn take(&self, v: Vec<Tile>) {
        let gliding = self.lifted() || self.row.borrow().iter().any(|s| s.v != 0.0);
        let old = self.tiles.replace(v);
        if self.holding() && self.held_at().is_none() {
            self.cancel(); // the app closed or was unpinned
        }
        let goal = self.goal(&self.size());
        let row = self.row.take();
        let tiles = self.tiles.borrow();
        let was = |i: usize| match tiles.get(i) {
            Some(t) => old.iter().position(|o| o.entry.id == t.entry.id),
            None => Some(old.len() + i - tiles.len()),
        };
        let spot = |(i, x): (usize, &f32)| was(i).filter(|_| gliding).and_then(|w| row.get(w).copied()).unwrap_or(Spot { x: *x, v: 0.0 });
        *self.row.borrow_mut() = goal.iter().enumerate().map(spot).collect();
    }

    /// Keeps the drawing surface only as wide as the dock can get, plus room for the labels.
    fn fit(&self) -> Result<()> {
        let (a, z) = (app(), self.size());
        let ends = rest(self.tiles.borrow().len(), self.kept(), &z, a.sw as f32);
        let w = ((ends[ends.len() - 1] - ends[ends.len() - 2] + 2.0 * (z.icon * (z.mag - 1.0) * 2.0 + 110.0 * a.scale)).ceil() as i32 + 1 & !1).min(a.sw);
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

    /// How many icons come before the first divider: Apps and the pinned ones.
    fn kept(&self) -> usize {
        let t = self.tiles.borrow();
        t.iter().position(|t| !t.pinned).unwrap_or(t.len().saturating_sub(1))
    }

    /// Where everything should rest now. A lifted icon leaves a gap where it would land.
    fn goal(&self, z: &Size) -> Vec<f32> {
        let (n, p, sw) = (self.tiles.borrow().len(), self.kept(), app().sw as f32);
        let to = self.drag.borrow().as_ref().filter(|d| d.phase == Phase::Held).map(|d| d.to);
        let (Some(i), Some(to)) = (self.held_at(), to) else { return rest(n, p, z, sw) };
        parted(n, p, i, to, self.row.borrow().get(i).map_or(0.0, |s| s.x), z, sw)
    }

    /// Where everything is right now, see `spread`.
    fn place(&self, z: &Size) -> (Vec<(f32, f32)>, [f32; 4]) {
        let g = ease(self.grow.get());
        let row: Vec<f32> = self.row.borrow().iter().map(|s| s.x).collect();
        spread(&row, z, self.mouse.get().filter(|_| g > 0.0 && z.mag > 1.0).map(|m| (m, g)))
    }

    fn render(&self) -> Result<()> {
        let t = Instant::now();
        let r = self.paint();
        trace::note("frame", t, self.mouse.get().unwrap_or(-1.0));
        r.and(self.paint_ghost())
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

    /// Draws the lifted icon in its own small window, or puts that window away.
    fn paint_ghost(&self) -> Result<()> {
        let (mut lift, mut art, drag) = (self.lift.borrow_mut(), self.art.borrow_mut(), self.drag.borrow());
        let (Some(d), Some(art)) = (drag.as_ref().filter(|_| self.lifted()), art.as_mut()) else {
            if lift.take().is_some() {
                let _ = unsafe { ShowWindow(self.ghost, SW_HIDE) };
            }
            return Ok(());
        };
        let (a, z) = (app(), self.size());
        let (label, space) = (art.label("Remove", a.light())?, 9.0 * a.scale);
        let new = lift.is_none();
        if new {
            let (w, h) = (label.width().max(z.lifted()) + 4.0, label.height() + space + z.lifted() + 4.0);
            *lift = Some(Surface::new(&a.gfx, self.ghost, w.ceil() as i32, h.ceil() as i32)?);
        }
        let surf = lift.as_ref().expect("just made");
        let ((mut x, mut y, mut s), mut alpha) = (d.at, 1.0);
        if let Phase::Back(t) = d.phase {
            let mix = |to: f32, from: f32| to + (from - to) * ease(t);
            match self.held_at().and_then(|i| self.boxes.borrow().get(i).copied()) {
                Some(b) => (x, y, s) = (mix(b.0 + b.1 / 2.0, x), mix(z.middle(b.1), y), mix(b.1, s)),
                None => alpha = t, // it has no place any more
            }
        }
        let (l, t) = ((x - surf.w as f32 / 2.0).floor(), (y + s / 2.0 + 2.0 - surf.h as f32).floor());
        let (to, top) = (surf.canvas(), y - s / 2.0 - t);
        to.clear();
        self.icons.paint(&to, &d.id, x - s / 2.0 - l, top, s);
        if d.to == Land::Gone {
            let (w, h) = (label.width(), label.height());
            to.put(label, ((surf.w as f32 - w) / 2.0).round(), (top - space - h).round(), w, h);
        }
        surf.present(l as i32, t as i32, (alpha * 255.0) as u8)?;
        if new {
            unsafe {
                let _ = ShowWindow(self.ghost, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(self.ghost, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
        Ok(())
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
        let (pos, [first, second, l, r]) = self.place(&z);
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
        let lifted = self.held_at().filter(|_| self.lifted());
        for (i, t) in tiles.iter().enumerate().filter(|(i, _)| Some(*i) != lifted) {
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
        }
        for lx in [Some(second), Some(first).filter(|x| second - x > 0.5)].into_iter().flatten().map(|x| x - x0 - 0.5) {
            for (c, part) in [(lx.floor(), 1.0 - lx.fract()), (lx.floor() + 1.0, lx.fract())] {
                to.fill(c as i32, (top + z.pad * 1.6) as i32, c as i32 + 1, (bottom - z.pad * 1.6) as i32, pixel(App::ink_on(light, 0.22 * part)));
            }
        }
        trace::note("last icon", t0, pos[pos.len() - 1].0);
        *self.boxes.borrow_mut() = pos;
        if let (true, Some(i)) = (self.inside.get() && !self.lifted(), self.hit()) {
            let (s, b) = (art.label(&tiles[i].entry.name, light)?, self.boxes.borrow()[i]);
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
        let (m, b) = (self.aim.get(), self.boxes.borrow());
        let cuts = [self.kept(), b.len().saturating_sub(1)];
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
        let held = self.drag.borrow().as_ref().is_some_and(|d| d.phase == Phase::Held);
        let mut p = POINT::default();
        if self.real.get() && (held || self.inside.get()) && unsafe { GetCursorPos(&mut p) }.is_ok() && (held || p.y >= app().sh - self.surf.borrow().as_ref().map_or(0, |s| s.h)) {
            self.aim.set(p.x as f32); // newer than the last mouse message
            self.high.set(p.y as f32);
        }
        if held {
            self.steer();
        }
        let inside = self.inside.get();
        let x = self.mouse.get().map(|m| follow(m, self.aim.get(), ms));
        self.mouse.set(x);
        let goal = self.goal(&self.size());
        let calm = self.row.borrow_mut().iter_mut().zip(&goal).fold(true, |calm, (s, to)| s.glide(*to, ms) && calm);
        let calm = self.carry(ms) && calm;
        let want = if inside { 1.0 } else { 0.0 };
        self.grow.set(toward(self.grow.get(), want, 150.0));
        let show = if !self.autohide() || inside || self.waking.get() || self.linger.get() || self.held.get() || self.drag.borrow().is_some() { 1.0 } else { 0.0 };
        self.shown.set(toward(self.shown.get(), show, 230.0));
        self.bounce.borrow_mut().retain(|_, t| t.elapsed().as_millis() < 1400);
        let still = calm && x.is_none_or(|x| x == self.aim.get()) && self.grow.get() == want && self.shown.get() == show && self.bounce.borrow().is_empty();
        if still {
            self.pace.set(false);
            if want == 0.0 {
                self.mouse.set(None);
            }
        }
        let _ = self.render();
        self.appear();
    }

    /// The number of the dragged icon, as long as it is in the dock.
    fn held_at(&self) -> Option<usize> {
        let drag = self.drag.borrow();
        let id = &drag.as_ref()?.id;
        self.tiles.borrow().iter().position(|t| t.entry.id == *id)
    }

    /// The mouse button is down on an icon, which may already follow the mouse.
    fn holding(&self) -> bool {
        self.drag.borrow().as_ref().is_some_and(|d| matches!(d.phase, Phase::Down | Phase::Held))
    }

    /// An icon is in the air, so the dock itself does not show it.
    fn lifted(&self) -> bool {
        self.drag.borrow().as_ref().is_some_and(|d| d.phase != Phase::Down)
    }

    /// Apps and the bin keep their places.
    fn movable(&self, i: usize) -> bool {
        i > 0 && i + 1 < self.tiles.borrow().len()
    }

    /// The button went down here. That becomes a click, or a drag when the mouse moves on.
    fn press(&self, x: f32, y: f32) {
        self.spent.set(false);
        self.drag.replace(None); // one that is still on its way is there now
        self.aim.set(x);
        self.high.set(y);
        let (n, z) = (self.tiles.borrow().len(), self.size());
        let Some(i) = self.hit().filter(|&i| i < n && !app().menu().open.get()) else { return };
        let mut c = POINT::default();
        let near = unsafe { GetCursorPos(&mut c) }.is_ok() && (c.x as f32 - x).hypot(c.y as f32 - y) < 24.0 * app().scale;
        self.real.set(near); // a test presses without the real mouse
        unsafe { SetCapture(self.hwnd) };
        let b = self.boxes.borrow()[i];
        *self.drag.borrow_mut() = Some(Drag {
            id: self.tiles.borrow()[i].entry.id.clone(),
            phase: Phase::Down,
            down: (x, y),
            hold: (b.0 + b.1 / 2.0 - x, z.middle(b.1) - y),
            off: rest(n, self.kept(), &z, app().sw as f32)[i] - x,
            at: Default::default(),
            far: false,
            to: Land::Home,
        });
    }

    /// The mouse moved with the button down on an icon.
    fn pull(&self, x: f32, y: f32) {
        self.high.set(y);
        let phase = self.drag.borrow().as_ref().map(|d| (d.phase, (x - d.down.0).hypot(y - d.down.1)));
        match phase {
            Some((Phase::Down, way)) if way <= 6.0 * app().scale || !self.held_at().is_some_and(|i| self.movable(i)) => return self.moved(x),
            Some((Phase::Down, _)) => self.lift_off(),
            _ => {}
        }
        self.aim.set(x);
        self.steer();
        self.animate();
    }

    /// The icon leaves the dock and follows the mouse from now on.
    fn lift_off(&self) {
        let Some((i, b)) = self.held_at().and_then(|i| Some((i, *self.boxes.borrow().get(i)?))) else { return };
        if let Some(d) = self.drag.borrow_mut().as_mut() {
            d.phase = Phase::Held;
            d.at = (b.0 + b.1 / 2.0, self.size().middle(b.1), b.1);
            d.to = if i < self.kept() { Land::Pin(i - 1) } else { Land::Home };
        }
        let _ = unsafe { RegisterHotKey(Some(self.hwnd), ESCAPE, MOD_NOREPEAT, VK_ESCAPE.0 as u32) };
        let _ = self.paint_ghost(); // before the dock leaves its place empty, so it never blinks
    }

    /// Works out where the held icon would land.
    fn steer(&self) {
        let (Some(i), n, p, z) = (self.held_at(), self.tiles.borrow().len(), self.kept(), self.size()) else { return };
        let (x, top) = (self.aim.get(), app().sh as f32 - z.gap - z.plate());
        let far = match self.drag.borrow_mut().as_mut().filter(|d| d.phase == Phase::Held) {
            Some(d) => {
                d.far = top - (self.high.get() + d.hold.1) > z.icon * if d.far { 1.2 } else { 1.5 };
                d.to = land(x + d.off, d.far, i, d.to, &rest(n, p, &z, app().sw as f32), p, &z);
                d.far
            }
            None => return,
        };
        if far { self.inside.set(false) } else { self.moved(x) }
    }

    /// Moves the lifted icon on. Returns whether it rests.
    fn carry(&self, ms: f32) -> bool {
        let mut drag = self.drag.borrow_mut();
        let Some(d) = drag.as_mut() else { return true };
        match d.phase {
            Phase::Down => true,
            Phase::Held => {
                let to = (self.aim.get() + d.hold.0, self.high.get() + d.hold.1, self.size().lifted());
                d.at = (follow(d.at.0, to.0, ms), follow(d.at.1, to.1, ms), follow(d.at.2, to.2, ms));
                d.at == to
            }
            Phase::Back(t) => {
                d.phase = Phase::Back(t - ms / 220.0);
                if t <= ms / 220.0 {
                    *drag = None;
                }
                false
            }
        }
    }

    /// Lets go of the held icon where it is, and saves the new order.
    fn put_down(&self) {
        let (Some(i), n, p) = (self.held_at(), self.tiles.borrow().len(), self.kept()) else { return self.cancel() };
        let Some((id, to)) = self.drag.borrow().as_ref().map(|d| (d.id.clone(), d.to)) else { return };
        let old = self.tiles.borrow().clone();
        let (new, q) = order(n, p, i, to, !old[i].wins.is_empty());
        self.fly_home();
        if to != Land::Home && (i >= p || !new.iter().copied().eq(0..n)) {
            let v: Vec<Tile> = new.iter().enumerate().map(|(j, &o)| Tile { pinned: j < q || j + 1 == new.len(), ..old[o].clone() }).collect();
            if to == Land::Gone {
                pin(&id, false);
            } else {
                let next = v[..q].iter().skip_while(|t| t.entry.id != id).nth(1).map(|t| t.entry.id.as_str());
                save(&pin_before(pins(), &id, next));
            }
            self.take(v);
            let _ = self.fit();
        }
        self.free();
    }

    /// Escape was pressed, or something else took the mouse: the icon goes back to where it was.
    fn cancel(&self) {
        self.spent.set(self.lifted());
        if self.lifted() { self.fly_home() } else { *self.drag.borrow_mut() = None }
        self.free();
    }

    /// From here the icon glides to its place in the dock.
    fn fly_home(&self) {
        if let Some(d) = self.drag.borrow_mut().as_mut() {
            (d.phase, d.to) = (Phase::Back(1.0), Land::Home);
        }
    }

    /// Gives the mouse and the Escape key back.
    fn free(&self) {
        unsafe {
            let _ = UnregisterHotKey(Some(self.hwnd), ESCAPE);
            if GetCapture() == self.hwnd {
                let _ = ReleaseCapture();
            }
            let mut p = POINT::default();
            if self.real.get() && GetCursorPos(&mut p).is_ok() && ![self.hwnd, self.ghost].contains(&WindowFromPoint(p)) {
                self.inside.set(false); // let go somewhere else
            }
        }
        self.track();
        self.stay();
        self.animate();
    }

    /// Ends a drag at once, because the dock is rebuilt or covered.
    fn stop(&self) {
        let drag = self.drag.replace(None);
        if let Some(d) = drag {
            self.spent.set(d.phase == Phase::Held);
            self.free();
            let _ = self.paint_ghost();
        }
        if !self.row.borrow().is_empty() {
            let goal = self.goal(&self.size());
            *self.row.borrow_mut() = goal.iter().map(|x| Spot { x: *x, v: 0.0 }).collect();
        }
    }

    /// Asks Windows to tell when the mouse leaves the dock. It tells at once when the mouse is somewhere else.
    fn track(&self) {
        unsafe {
            let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 });
        }
    }

    /// The place on the screen a mouse message is about.
    fn on_screen(&self, l: LPARAM) -> (f32, f32) {
        let h = self.surf.borrow().as_ref().map_or(0, |s| s.h);
        (lo(l) as f32 + self.left(), (hi(l) + app().sh - h) as f32)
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
        let (tiles, boxes, drag, lifted) = (self.tiles.borrow(), self.boxes.borrow(), self.drag.borrow(), self.held_at().filter(|_| self.lifted()));
        let line = |(i, t): (usize, &Tile)| {
            let x = boxes.get(i).map_or(0.0, |b| b.0 + b.1 / 2.0);
            let held = drag.as_ref().filter(|_| lifted == Some(i)).map_or(String::new(), |d| format!(" | lands at {:?}", d.to));
            format!("{} | {} | pinned={} | x={x:.0}{held} | windows={}", t.entry.name, t.entry.id, t.pinned, t.wins.len())
        };
        tiles.iter().enumerate().map(line).collect::<Vec<_>>().join("\n")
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

/// The saved list with `id` in front of `next`, or at the end. Apps in it that the dock cannot show right now stay in it.
fn pin_before(mut v: Vec<String>, id: &str, next: Option<&str>) -> Vec<String> {
    v.retain(|p| !p.eq_ignore_ascii_case(id));
    let at = next.and_then(|n| v.iter().position(|p| p.eq_ignore_ascii_case(n))).unwrap_or(v.len());
    v.insert(at, id.into());
    v
}

impl Win for Dock {
    fn msg(&self, h: HWND, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        match m {
            WM_MOUSEMOVE if self.holding() => {
                let (x, y) = self.on_screen(l);
                if w.0 & MK_LBUTTON.0 as usize != 0 {
                    self.pull(x, y);
                } else if self.real.get() {
                    self.cancel(); // the button came up without a word
                }
            }
            WM_MOUSEMOVE => {
                if !self.inside.get() {
                    self.track();
                }
                self.real.set(true);
                self.moved(self.on_screen(l).0);
            }
            WM_MOUSELEAVE if self.holding() => {}
            WM_MOUSELEAVE => self.left_alone(),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let (x, y) = self.on_screen(l);
                self.press(x, y);
            }
            WM_CAPTURECHANGED | WM_HOTKEY => {
                if self.holding() {
                    self.cancel();
                }
            }
            WM_RBUTTONUP if self.holding() => {}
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
                let (x, y) = self.on_screen(l);
                self.aim.set(x);
                let pressed = self.holding();
                if pressed {
                    self.pull(x, y);
                    if self.lifted() {
                        self.put_down();
                        return Some(LRESULT(0));
                    }
                }
                let over = self.hit().filter(|_| hi(l) >= 0);
                // Apps and the bin cannot be dragged, so letting them go somewhere else does nothing.
                let i = if pressed { self.held_at().filter(|&i| self.movable(i) || over == Some(i)) } else { over };
                if pressed {
                    *self.drag.borrow_mut() = None;
                    self.free();
                }
                if self.spent.replace(false) {
                    // the end of a cancelled drag
                } else if app().menu().open.get() {
                    app().menu().close();
                } else if let Some(i) = i {
                    self.click(i);
                }
            }
            WM_RBUTTONUP => {
                self.aim.set(self.on_screen(l).0);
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

    const SIZE: Size = Size { icon: 50.0, pad: 16.0, space: 12.5, mag: 1.5, gap: 7.5, label: 42.5 };

    /// Moves the mouse over the whole dock in tiny steps. Every icon and both ends have to glide: never further
    /// than the mouse itself, and never back and forth, or the dock looks as if it shakes.
    #[test]
    fn icons_glide_without_shaking() {
        let z = SIZE;
        let mut worst = (0.0f32, 0.0, 0);
        let mut turns = 0;
        for (n, p) in [(14, 11), (12, 11), (3, 2)] {
            let row = rest(n, p, &z, 1920.0);
            let at = |m: f32| {
                let (t, ends) = spread(&row, &z, Some((m, 1.0)));
                t.iter().map(|t| t.0 + t.1 / 2.0).chain(ends).collect::<Vec<_>>()
            };
            let (l, r) = (row[n + 2], row[n + 3]);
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
        let row = rest(14, 11, &z, 1920.0);
        let (t, [_, _, l, r]) = spread(&row, &z, None);
        assert!((l + r - 1920.0).abs() < 0.01 && t.iter().all(|t| t.1 == 50.0) && (t[1].0 - t[0].0 - 62.5).abs() < 0.01 && (t[13].0 - t[12].0 - 87.5).abs() < 0.01);
        let (g, _) = spread(&row, &z, Some((t[13].0 + 25.0, 1.0)));
        assert!((g[13].1 - 75.0).abs() < 0.01 && (g[13].0 - t[13].0 + 12.5).abs() < 0.01);
        assert!(g.windows(2).all(|w| w[1].0 > w[0].0 + w[0].1 + 10.0), "icons may not touch");
        assert!(worst.0 <= 0.25 && turns == 0, "for a mouse step of 0.25 pixels, icon {} jumps {:.1} pixels at x={:.0}; {turns} moves in the wrong direction", worst.2, worst.0, worst.1);
    }

    /// A dock with Apps, five pinned icons, two open apps and the bin.
    fn nine() -> Vec<f32> {
        rest(9, 6, &SIZE, 1920.0)
    }

    #[test]
    fn a_held_icon_finds_its_place() {
        let home = nine();
        let (step, divider) = (62.5, home[9]);
        let at = |x: f32, i: usize, was: Land| land(x, false, i, was, &home, 6, &SIZE);
        for i in 1..6 {
            assert_eq!(at(home[i], i, Land::Pin(i - 1)), Land::Pin(i - 1), "a lifted icon starts where it was");
            for k in 1..6 {
                assert_eq!(at(home[k], i, Land::Pin(i - 1)), Land::Pin(k - 1));
            }
            assert_eq!((at(-500.0, i, Land::Pin(2)), at(3000.0, i, Land::Pin(2))), (Land::Pin(0), Land::Pin(4)), "never past Apps or the divider");
            assert_eq!(land(home[i], true, i, Land::Pin(i - 1), &home, 6, &SIZE), Land::Gone);
            assert_eq!(at(home[3], i, Land::Gone), Land::Pin(2), "and it can come back");
        }
        // A trembling hand between two places changes its mind once at most.
        let mut was = Land::Pin(1);
        let mut turns = 0;
        for k in 0..200 {
            let to = at(home[2] + step * 0.6 + if k % 2 == 0 { 2.0 } else { -2.0 }, 2, was);
            turns += (to != was) as u32;
            was = to;
        }
        assert_eq!((turns, was), (1, Land::Pin(2)));
        // An open app is pinned as soon as it passes the divider, and has one place more to choose from.
        for i in [6, 7] {
            assert_eq!(at(home[i], i, Land::Home), Land::Home);
            assert_eq!(at(divider + 1.0, i, Land::Home), Land::Home);
            assert_eq!(at(divider - 1.0, i, Land::Home), Land::Pin(5));
            assert_eq!(at(divider + 1.0, i, Land::Pin(5)), Land::Pin(5));
            assert_eq!(at(home[7], i, Land::Pin(5)), Land::Home);
            assert_eq!(at(home[1], i, Land::Pin(5)), Land::Pin(0));
            assert_eq!(land(home[2], true, i, Land::Pin(1), &home, 6, &SIZE), Land::Home, "nothing to remove");
        }
        let bare = rest(3, 1, &SIZE, 1920.0); // no pinned icons yet
        assert_eq!(land(bare[0], false, 1, Land::Home, &bare, 1, &SIZE), Land::Pin(0));
    }

    #[test]
    fn a_drop_gives_the_new_order() {
        // 0 Apps, 1 to 3 pinned, 4 and 5 open, 6 bin
        assert_eq!(order(7, 4, 1, Land::Pin(2), false), (vec![0, 2, 3, 1, 4, 5, 6], 4));
        assert_eq!(order(7, 4, 3, Land::Pin(0), true), (vec![0, 3, 1, 2, 4, 5, 6], 4));
        assert_eq!(order(7, 4, 2, Land::Pin(1), false), ((0..7).collect(), 4));
        assert_eq!(order(7, 4, 5, Land::Pin(1), true), (vec![0, 1, 5, 2, 3, 4, 6], 5)); // pins an open app
        assert_eq!(order(7, 4, 4, Land::Pin(3), true), ((0..7).collect(), 5));
        assert_eq!(order(7, 4, 2, Land::Gone, false), (vec![0, 1, 3, 4, 5, 6], 3));
        assert_eq!(order(7, 4, 2, Land::Gone, true), (vec![0, 1, 3, 4, 5, 2, 6], 3)); // still open, so it stays visible
        assert_eq!(order(3, 2, 1, Land::Gone, true), (vec![0, 1, 2], 1));
    }

    #[test]
    fn nothing_gets_lost_and_apps_and_bin_never_move() {
        for (n, open) in (2..10).flat_map(|n| [(n, true), (n, false)]) {
            for (p, i) in (1..n).flat_map(|p| (0..n).map(move |i| (p, i))) {
                for to in (0..n + 2).map(Land::Pin).chain([Land::Home, Land::Gone]) {
                    let (v, q) = order(n, p, i, to, open);
                    let mut all = v.clone();
                    all.sort();
                    let gone = to == Land::Gone && !open && i > 0 && i + 1 < n;
                    assert_eq!(all, (0..n).filter(|&k| !gone || k != i).collect::<Vec<_>>(), "{n} {p} {i} {to:?}");
                    assert_eq!((v[0], v[v.len() - 1]), (0, n - 1));
                    assert!(q >= 1 && q < v.len());
                    let others = |v: &[usize]| v.iter().copied().filter(|&k| k != i).collect::<Vec<_>>();
                    assert_eq!(others(&v), others(&(0..n).collect::<Vec<_>>()), "the others keep their order");
                    // The gap is exactly where the icon lands, so nothing moves after the drop.
                    if to != Land::Gone {
                        let (gap, done) = (parted(n, p, i, to, 0.0, &SIZE, 1920.0), rest(n, q, &SIZE, 1920.0));
                        assert!(v.iter().enumerate().all(|(j, &o)| gap[o] == done[j]) && gap[n..] == done[n..]);
                    }
                }
            }
        }
    }

    #[test]
    fn the_saved_list_keeps_every_pin() {
        let list = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        assert_eq!(pin_before(list("a b c d"), "d", Some("b")), list("a d b c"));
        assert_eq!(pin_before(list("a b c d"), "a", None), list("b c d a"));
        assert_eq!(pin_before(list("a gone b c"), "c", Some("b")), list("a gone c b")); // "gone" is not installed right now
        assert_eq!(pin_before(list("a b"), "new", Some("a")), list("new a b"));
        assert_eq!(pin_before(list("App a APP b"), "app", Some("B")), list("a app b")); // never twice
        assert_eq!(pin_before(list("a b"), "b", Some("missing")), list("a b"));
        assert_eq!(pin_before(vec![], "a", None), list("a"));
    }

    #[test]
    fn places_glide_the_same_at_any_frame_rate() {
        let run = |ms: f32, time: f32| {
            let (mut s, mut worst, mut t) = (Spot { x: 100.0, v: 0.0 }, 0.0f32, 0.0);
            while t < time {
                let old = s.x;
                s.glide(162.5, ms);
                assert!(s.x >= old && s.x <= 162.5, "it never turns back or swings over");
                (worst, t) = (worst.max((s.x - old) / ms), t + ms);
            }
            (s, worst)
        };
        let ((a, worst), (b, _), (c, _)) = (run(6.0, 192.0), run(1.0, 192.0), run(16.0, 192.0)); // about 165, 1000 and 60 frames per second
        assert!((a.x - b.x).abs() < 0.05 && (a.x - c.x).abs() < 0.05, "{} {} {}", a.x, b.x, c.x);
        assert!(worst < 0.52, "at most 0.52 pixels per millisecond, which is 3 per frame at 165 frames per second: {worst}");
        let (end, _) = run(16.0, 600.0);
        assert_eq!((end.x, end.v), (162.5, 0.0)); // it comes to rest, so the dock can stop drawing
    }

    /// Drags one icon through the whole dock, up and out of it, and back, and looks at every icon once per millisecond.
    #[test]
    fn a_drag_never_makes_icons_jump() {
        let z = SIZE;
        for (n, p, i) in [(9, 6, 1), (9, 6, 5), (9, 6, 7), (4, 2, 2), (3, 1, 1)] {
            let home = rest(n, p, &z, 1920.0);
            let mut row: Vec<Spot> = home.iter().map(|x| Spot { x: *x, v: 0.0 }).collect();
            let mut to = if i < p { Land::Pin(i - 1) } else { Land::Home };
            let (l, r) = (home[0] - 100.0, home[n - 1] + 100.0);
            let (mut worst, mut seen) = (0.0f32, vec![]);
            let mut tick = |x: f32, far: bool, to: &mut Land| {
                *to = land(x, far, i, *to, &home, p, &z);
                if seen.last() != Some(to) {
                    seen.push(*to);
                }
                let goal = parted(n, p, i, *to, row[i].x, &z, 1920.0);
                let mut calm = true;
                for (k, (s, x)) in row.iter_mut().zip(&goal).enumerate() {
                    let old = s.x;
                    calm &= s.glide(*x, 1.0);
                    if k != i {
                        worst = worst.max((s.x - old).abs());
                    }
                }
                calm
            };
            for k in 0..=((r - l) * 2.0) as i32 {
                let x = if k as f32 <= r - l { l + k as f32 } else { 2.0 * r - l - k as f32 }; // there and back, 1000 pixels per second
                tick(x, false, &mut to);
            }
            (0..60).for_each(|k| _ = tick(home[i], k % 20 < 10, &mut to)); // nervously in and out of the dock
            let calm = (0..800).fold(false, |_, _| tick(home[i], false, &mut to));
            assert!(calm, "everything comes to rest");
            assert_eq!(to, if i < p { Land::Pin(i - 1) } else { Land::Home }, "back where it started");
            assert!(row.iter().zip(&home).all(|(s, x)| (s.x - x).abs() < 0.01));
            assert!(worst < 0.7, "an icon moved {worst} pixels in one millisecond");
            let pins = seen.iter().filter(|s| matches!(s, Land::Pin(_))).count();
            assert!(pins >= p - (i < p) as usize, "it was offered every place: {seen:?}");
        }
    }
}
