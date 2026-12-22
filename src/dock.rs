//! The dock: pinned and running apps on a sheet of glass.
use crate::{
    app::app,
    appbar,
    apps::{self, Entry, Pixels},
    cfg,
    gfx::*,
    glass::Glass,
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
    sync::mpsc::{Sender, channel},
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        },
        System::{Ole::OleInitialize, SystemInformation::GetTickCount64},
        UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::*,
};
use windows_numerics::{Matrix3x2, Vector2};

const BIN: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";
const APPS: &str = "mac-shell:apps";
const ICON: u32 = WM_APP + 1;
const FRAME: usize = 1;

struct Tile {
    entry: Entry,
    pinned: bool,
    wins: Vec<HWND>,
}

struct Art {
    px: Pixels,
    full: bool, // the picture already fills its square, so it needs no tile behind it
    bmp: RefCell<Option<ID2D1Bitmap>>,
}

pub struct Dock {
    pub hwnd: HWND,
    pub glass: Glass,
    surf: RefCell<Option<Surface>>,
    tiles: RefCell<Vec<Tile>>,
    art: RefCell<HashMap<String, Option<Art>>>,
    ask: Sender<(String, i32)>,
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
    fn now() -> Self {
        let (c, s) = (app().cfg(), app().scale);
        let icon = c.n("dock.size", 48.0, 24.0, 96.0) * s;
        Self {
            icon,
            pad: (icon * 0.17).round(),
            space: icon * 0.13,
            mag: c.n("dock.magnify", 1.45, 1.0, 2.2),
            gap: c.n("dock.gap", 8.0, 0.0, 40.0) * s,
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
        let (ask, jobs) = channel::<(String, i32)>();
        let to = hwnd.0 as isize;
        // Icons come from disk, so a helper thread loads them.
        std::thread::spawn(move || unsafe {
            let _ = OleInitialize(None);
            for (id, px) in jobs {
                let r = Box::into_raw(Box::new((id.clone(), apps::icon(&id, px))));
                if PostMessageW(Some(HWND(to as *mut _)), ICON, WPARAM(0), LPARAM(r as isize)).is_err() {
                    drop(Box::from_raw(r));
                }
            }
        });
        let d = Rc::new(Self {
            hwnd,
            glass: Glass::new(c)?,
            surf: Default::default(),
            tiles: Default::default(),
            art: Default::default(),
            ask,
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

    fn autohide(&self) -> bool {
        app().cfg().b("dock.autohide", false)
    }

    pub fn layout(&self) -> Result<()> {
        let (a, z) = (app(), Size::now());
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
        self.art.borrow_mut().clear();
        *self.surf.borrow_mut() = Some(Surface::new(&a.gfx, self.hwnd, a.sw, z.height().ceil() as i32)?);
        self.glass.place(0, a.sh - z.height() as i32, a.sw, z.height().ceil() as i32, a.corner())?;
        a.tint(&self.glass)?;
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
        let z = Size::now();
        let px = (z.icon * z.mag).ceil() as i32;
        for t in &v {
            if t.entry.id != APPS && !self.art.borrow().contains_key(&t.entry.id) {
                self.art.borrow_mut().insert(t.entry.id.clone(), None);
                let _ = self.ask.send((t.entry.id.clone(), px));
            }
        }
        *self.tiles.borrow_mut() = v;
        self.render()
    }

    /// Icon positions for the current mouse position: (left, size) for every tile, then the glass edges.
    fn place(&self, z: &Size) -> (Vec<(f32, f32)>, f32, f32) {
        let n = self.tiles.borrow().len();
        let step = z.icon + z.space;
        let split = z.space * 2.0; // room for the divider before the recycle bin
        let total = n as f32 * step - z.space + split;
        let left = (app().sw as f32 - total) / 2.0;
        let base = |i: usize| left + i as f32 * step + if i + 1 == n { split } else { 0.0 };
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
            if i + 1 == n {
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
        let (a, z) = (app(), Size::now());
        let surf = self.surf.borrow();
        let Some(surf) = surf.as_ref() else { return Ok(()) };
        let tiles = self.tiles.borrow();
        if tiles.is_empty() {
            return Ok(());
        }
        let (pos, l, r) = self.place(&z);
        let h = surf.h as f32;
        let slide = (1.0 - self.shown.get()) * (z.plate() + z.gap + 4.0);
        let bottom = h - z.gap + slide;
        let top = bottom - z.plate();
        let radius = (z.icon * 0.225 + z.pad).max(a.corner()).min(z.plate() / 2.0);
        self.glass.shape(l, top, r - l, z.plate(), radius)?;
        let now = unsafe { GetTickCount64() };
        let light = a.light();
        let active = a.entry(a.active.get()).map(|e| e.id);
        surf.draw(|rt| unsafe {
            rt.SetTransform(&Matrix3x2::translation(l, top));
            panel_edge(rt, r - l, z.plate(), radius, light)?;
            // Nearly invisible fill, so clicks between icons land on the dock.
            rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(0.0, 0.0, r - l, z.plate()), radiusX: radius, radiusY: radius }, &brush(rt, rgba(0.5, 0.5, 0.5, 0.012))?);
            rt.SetTransform(&Matrix3x2::identity());
            let dot = brush(rt, a.ink(0.75))?;
            for (i, t) in tiles.iter().enumerate() {
                let (x, s) = pos[i];
                let lift = self.bounce.borrow().get(&t.entry.id).map_or(0.0, |b| {
                    let p = (now - b) as f32 / 1000.0;
                    if p < 1.4 { (p * PI / 0.47).sin().abs() * z.icon * 0.28 * (1.0 - p / 1.6) } else { 0.0 }
                });
                let y = bottom - z.pad - s - lift;
                self.tile(rt, t, x, y, s, light)?;
                if !t.wins.is_empty() {
                    let front = active.as_ref() == Some(&t.entry.id);
                    let q = if front { 2.4 } else { 1.9 } * a.scale;
                    rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x + s / 2.0, Y: bottom - z.pad * 0.46 }, radiusX: q, radiusY: q }, &dot);
                }
                if i + 1 == tiles.len() {
                    let lx = (x - z.space * 1.5).round();
                    rt.FillRectangle(&rect(lx, top + z.pad * 1.6, lx + 1.0, bottom - z.pad * 1.6), &brush(rt, a.ink(0.22))?);
                }
            }
            if let (true, Some(i)) = (self.inside.get(), self.hit()) {
                let f = a.gfx.font(13.0 * a.scale, 500)?;
                let name = &tiles[i].entry.name;
                let w = text_width(&a.gfx, &f, name)? + 22.0 * a.scale;
                let (x, s) = pos[i];
                let cx = (x + s / 2.0).clamp(w / 2.0 + 4.0, a.sw as f32 - w / 2.0 - 4.0);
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
        surf.present(0, a.sh - surf.h, 255)
    }

    fn tile(&self, rt: &ID2D1RenderTarget, t: &Tile, x: f32, y: f32, s: f32, light: bool) -> Result<()> {
        let plates = app().cfg().b("dock.icon_plates", true);
        let rr = D2D1_ROUNDED_RECT { rect: rect(x, y, x + s, y + s), radiusX: s * 0.225, radiusY: s * 0.225 };
        unsafe {
            if t.entry.id == APPS {
                // Our own drawing: a grid of coloured dots.
                rt.FillRoundedRectangle(&rr, &vertical(rt, y, s, [0.98, 0.98, 1.0], [0.88, 0.89, 0.93])?);
                let cols = [(1.0, 0.27, 0.23), (1.0, 0.62, 0.04), (0.2, 0.78, 0.35), (0.04, 0.52, 1.0), (0.69, 0.32, 0.87), (1.0, 0.8, 0.0), (0.35, 0.78, 0.98), (1.0, 0.22, 0.45), (0.55, 0.55, 0.6)];
                for (i, c) in cols.iter().enumerate() {
                    let (cx, cy) = (x + s * (0.27 + 0.23 * (i % 3) as f32), y + s * (0.27 + 0.23 * (i / 3) as f32));
                    let q = s * 0.08;
                    rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(cx - q, cy - q, cx + q, cy + q), radiusX: q * 0.55, radiusY: q * 0.55 }, &brush(rt, rgba(c.0, c.1, c.2, 1.0))?);
                }
                return self.rim(rt, &rr, light);
            }
            let art = self.art.borrow();
            let Some(Some(p)) = art.get(&t.entry.id) else {
                rt.FillRoundedRectangle(&rr, &brush(rt, app().ink(0.12))?); // icon still loading
                return Ok(());
            };
            if p.bmp.borrow().is_none() {
                let n = p.px.size;
                *p.bmp.borrow_mut() = Some(rt.CreateBitmap(
                    D2D_SIZE_U { width: n, height: n },
                    Some(p.px.data.as_ptr() as *const _),
                    n * 4,
                    &D2D1_BITMAP_PROPERTIES {
                        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                        dpiX: 96.0,
                        dpiY: 96.0,
                    },
                )?);
            }
            let bmp = p.bmp.borrow();
            let bmp = bmp.as_ref().unwrap();
            let draw = |i: f32| rt.DrawBitmap(bmp, Some(&rect(x + i, y + i, x + s - i, y + s - i)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            if !plates || t.entry.id == BIN {
                draw(0.0);
            } else if p.full {
                let k = s / p.px.size as f32;
                let b = rt.CreateBitmapBrush(bmp, None, None)?;
                b.SetInterpolationMode(D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
                b.SetTransform(&(Matrix3x2::scale(k, k) * Matrix3x2::translation(x, y)));
                rt.FillRoundedRectangle(&rr, &b);
                self.rim(rt, &rr, light)?;
            } else {
                rt.FillRoundedRectangle(&rr, &vertical(rt, y, s, [1.0, 1.0, 1.0], [0.90, 0.91, 0.94])?);
                draw(s * 0.14);
                self.rim(rt, &rr, light)?;
            }
        }
        Ok(())
    }

    /// Bright top edge and dark outline, like a cut piece of glass.
    fn rim(&self, rt: &ID2D1RenderTarget, rr: &D2D1_ROUNDED_RECT, light: bool) -> Result<()> {
        unsafe {
            rt.DrawRoundedRectangle(rr, &brush(rt, rgba(0.0, 0.0, 0.0, if light { 0.14 } else { 0.3 }))?, 1.0, None);
            let i = D2D1_ROUNDED_RECT { rect: rect(rr.rect.left + 1.0, rr.rect.top + 1.0, rr.rect.right - 1.0, rr.rect.bottom - 1.0), radiusX: rr.radiusX - 1.0, radiusY: rr.radiusY - 1.0 };
            rt.DrawRoundedRectangle(&i, &brush(rt, rgba(1.0, 1.0, 1.0, 0.35))?, 1.0, None);
        }
        Ok(())
    }

    fn hit(&self) -> Option<usize> {
        let m = self.mouse.get()?;
        let sp = Size::now().space / 2.0;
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
            _ if id == APPS => crate::toggle_search(),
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
        let (a, z) = (app(), Size::now());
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
            v.push(Item::new(if taskbar::is_hidden_by_us() { "Show Windows Taskbar" } else { "Hide Windows Taskbar" }, || {
                if taskbar::is_hidden_by_us() { taskbar::restore() } else { taskbar::hide() }
            }));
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

fn vertical(rt: &ID2D1RenderTarget, y: f32, s: f32, a: [f32; 3], b: [f32; 3]) -> Result<ID2D1LinearGradientBrush> {
    let stop = |p: f32, c: [f32; 3]| D2D1_GRADIENT_STOP { position: p, color: rgba(c[0], c[1], c[2], 1.0) };
    unsafe {
        let st = rt.CreateGradientStopCollection(&[stop(0.0, a), stop(1.0, b)], D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
        rt.CreateLinearGradientBrush(
            &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: 0.0, Y: y }, endPoint: Vector2 { X: 0.0, Y: y + s } },
            None,
            &st,
        )
    }
}

/// True when the outer edge of the picture is solid, so it should fill the tile itself.
fn fills_square(p: &Pixels) -> bool {
    let n = p.size as usize;
    let i = n / 12;
    let solid = |x: usize, y: usize| p.data[(y * n + x) * 4 + 3] > 230;
    let mut hit = 0;
    let mut all = 0;
    for k in (n / 4..n * 3 / 4).step_by(2) {
        for (x, y) in [(k, i), (k, n - 1 - i), (i, k), (n - 1 - i, k)] {
            all += 1;
            hit += solid(x, y) as usize;
        }
    }
    hit * 100 >= all * 92 && [(i, i), (n - 1 - i, i), (i, n - 1 - i), (n - 1 - i, n - 1 - i)].iter().filter(|c| solid(c.0, c.1)).count() >= 3
}

fn file_name(p: &str) -> String {
    std::path::Path::new(p).file_stem().map(|s| s.to_string_lossy().into()).unwrap_or_else(|| p.into())
}

fn pin_file() -> std::path::PathBuf {
    cfg::dir().join("pins.txt")
}

fn pins() -> Vec<String> {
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
                self.mouse.set(Some(lo(l) as f32));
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
                self.mouse.set(Some(lo(l) as f32));
                if let Some(i) = self.hit() {
                    self.click(i);
                }
            }
            WM_RBUTTONUP => {
                self.mouse.set(Some(lo(l) as f32));
                if let Some(i) = self.hit() {
                    let _ = self.context(i);
                }
            }
            ICON => {
                let (id, px) = *unsafe { Box::from_raw(l.0 as *mut (String, Option<Pixels>)) };
                if let Some(px) = px {
                    self.art.borrow_mut().insert(id, Some(Art { full: fills_square(&px), px, bmp: Default::default() }));
                    let _ = self.render();
                }
            }
            appbar::NOTIFY => {}
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

