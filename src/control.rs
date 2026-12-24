//! Control Center: Wi-Fi, Bluetooth, dark mode, brightness and sound on one piece of glass.
use crate::{
    app::app,
    apps,
    gfx::*,
    glass::{Compose, Glass},
    radio::{self, Kind, Radios},
    sys,
    win::*,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::D2D_RECT_F, *},
            DirectWrite::*,
        },
        UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::*,
};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Wifi,
    WifiMore,
    Bluetooth,
    BluetoothMore,
    Dark,
    Display,
    Sound,
    More,
}
use Part::*;

impl Part {
    fn slides(self) -> bool {
        matches!(self, Display | Sound)
    }
}

/// Everything the panel shows. It is only drawn again when something in here changed.
#[derive(Clone, PartialEq, Default, Debug)]
struct Shown {
    dark: bool,
    screen: Option<u32>,
    sound: Option<(u32, bool)>,
    radios: Option<Radios>, // not known until Windows has answered
}

pub struct Control {
    hwnd: HWND,
    glass: Glass,
    surf: RefCell<Option<Surface>>,
    shown: RefCell<Shown>,
    pos: Cell<(i32, i32)>,
    hover: Cell<Option<Part>>,
    pressed: Cell<Option<Part>>,
    focus: Cell<Option<Part>>, // chosen with the keyboard
    asked: Cell<usize>,        // number of the last question about the radios
    waiting: Cell<bool>,
    pub open: Cell<bool>,
}

const W: f32 = 312.0;
const PAD: f32 = 12.0;
const GAP: f32 = 10.0;
const TOP: f32 = 112.0;
const LEFT: f32 = 172.0;
const SLIDER: f32 = 62.0;
const TRACK: f32 = 36.0; // from the edge of a tile to its slider
const KNOB: f32 = 24.0;

/// Where everything is, before scaling, and the height of the panel.
fn layout(screen: bool, sound: bool) -> (Vec<(Part, D2D_RECT_F)>, f32) {
    let mut v = vec![];
    let half = TOP / 2.0;
    for (i, (switch, more)) in [(Wifi, WifiMore), (Bluetooth, BluetoothMore)].into_iter().enumerate() {
        let t = PAD + half * i as f32;
        v.push((switch, rect(PAD, t, PAD + 48.0, t + half)));
        v.push((more, rect(PAD + 48.0, t, PAD + LEFT, t + half)));
    }
    v.push((Dark, rect(PAD + LEFT + GAP, PAD, W - PAD, PAD + TOP)));
    let mut y = PAD + TOP + GAP;
    for p in [(Display, screen), (Sound, sound)].into_iter().filter(|p| p.1) {
        v.push((p.0, rect(PAD, y, W - PAD, y + SLIDER)));
        y += SLIDER + GAP;
    }
    v.push((More, rect(PAD, y - 3.0, W - PAD, y + 23.0)));
    (v, y + 23.0 + 7.0)
}

/// The value (0 to 100) for a mouse position on a slider.
fn value(x: f32, tile: &D2D_RECT_F) -> u32 {
    let (l, r) = (tile.left + TRACK + KNOB / 2.0, tile.right - TRACK - KNOB / 2.0);
    ((x - l) / (r - l) * 100.0).round().clamp(0.0, 100.0) as u32
}

impl Control {
    pub fn new(c: &Compose) -> Result<Rc<Self>> {
        let m = Rc::new(Self {
            hwnd: create(w!("mac-shell control"), true)?,
            glass: Glass::new(c)?,
            surf: Default::default(),
            shown: Default::default(),
            pos: Default::default(),
            hover: Default::default(),
            pressed: Default::default(),
            focus: Default::default(),
            asked: Default::default(),
            waiting: Default::default(),
            open: Default::default(),
        });
        attach(m.hwnd, m.clone());
        Ok(m)
    }

    fn layout(&self) -> (Vec<(Part, D2D_RECT_F)>, f32) {
        let s = self.shown.borrow();
        layout(s.screen.is_some(), s.sound.is_some())
    }

    /// Opens the panel with its top right corner here.
    pub fn show(&self, right: i32, top: i32) -> Result<()> {
        self.hover.set(None);
        self.pressed.set(None);
        self.focus.set(None);
        self.read();
        let a = app();
        self.pos.set((right.min(a.sw - (6.0 * a.scale) as i32) - (W * a.scale).ceil() as i32, top));
        self.fit()?;
        self.open.set(true);
        self.glass.show(true);
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetWindowPos(self.glass.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            let _ = SetForegroundWindow(self.hwnd);
        }
        self.ask(None);
        Ok(())
    }

    /// Makes the window as large as its contents, in today's colours, and draws it.
    fn fit(&self) -> Result<()> {
        let a = app();
        let (w, h) = ((W * a.scale).ceil() as i32, (self.layout().1 * a.scale).ceil() as i32);
        *self.surf.borrow_mut() = Some(Surface::new(&a.gfx, self.hwnd, w, h)?);
        a.tint(&self.glass, 1.0)?;
        let (x, y) = self.pos.get();
        self.glass.place(x, y, w, h, a.corner() * 1.3)?;
        self.render()
    }

    pub fn close(&self) {
        if self.open.replace(false) {
            self.glass.show(false);
            unsafe {
                let _ = ReleaseCapture();
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            *self.surf.borrow_mut() = None; // free the pixels while it is closed
            unsafe {
                let _ = PostMessageW(Some(app().main), crate::REFRESH, WPARAM(0), LPARAM(0)); // the bar unmarks its icon
            }
        }
    }

    fn read(&self) {
        let mut s = self.shown.borrow_mut();
        s.dark = !app().light();
        s.screen = sys::brightness();
        s.sound = sys::volume();
    }

    /// Something may have changed outside the panel. Called every two seconds, and when Windows changes its colours.
    pub fn refresh(&self) {
        if !self.open.get() || self.pressed.get().is_some_and(Part::slides) {
            return;
        }
        let old = self.shown.borrow().clone();
        self.read();
        let new = self.shown.borrow().clone();
        if (old.dark, old.screen.is_some(), old.sound.is_some()) != (new.dark, new.screen.is_some(), new.sound.is_some()) {
            let _ = self.fit();
        } else if old != new {
            let _ = self.render();
        }
        if !self.waiting.get() {
            self.ask(None);
        }
    }

    fn ask(&self, change: Option<(Kind, bool)>) {
        self.asked.set(self.asked.get() + 1);
        self.waiting.set(true);
        radio::ask(app().main, self.asked.get(), change);
    }

    /// Windows answered. Only the answer to the last question counts.
    pub fn radios(&self, ask: usize, r: Radios) {
        if ask == self.asked.get() {
            self.waiting.set(false);
            let new = Some(r);
            if self.shown.borrow().radios != new {
                self.shown.borrow_mut().radios = new;
                let _ = self.render();
            }
        }
    }

    fn switch(&self, k: Kind) {
        let mut s = self.shown.borrow_mut();
        let Some(r) = s.radios.as_mut() else { return };
        let it = if k == Kind::Wifi { &mut r.wifi } else { &mut r.bluetooth };
        let Some(on) = it.as_mut() else { return };
        *on = !*on; // shown at once, and corrected by the answer if Windows refuses
        let on = *on;
        drop(s);
        self.ask(Some((k, on)));
    }

    fn set(&self, p: Part, v: u32) {
        let mut s = self.shown.borrow_mut();
        let sound = Some((v, v == 0 && s.sound.is_some_and(|s| s.1))); // any sound at all also ends a mute
        match p {
            Display if s.screen != Some(v) => {
                sys::set_brightness(v);
                s.screen = Some(v);
            }
            Sound if s.sound != sound => {
                sys::set_volume(v);
                s.sound = sound;
            }
            _ => return,
        }
        drop(s);
        let _ = self.render();
        if p == Sound {
            unsafe {
                let _ = PostMessageW(Some(app().main), crate::REFRESH, WPARAM(0), LPARAM(0)); // the bar shows the volume too
            }
        }
    }

    fn step(&self, p: Part, d: i32) {
        let now = match p {
            Display => self.shown.borrow().screen,
            _ => self.shown.borrow().sound.map(|s| if s.1 { 0 } else { s.0 }),
        };
        if let Some(now) = now {
            self.set(p, (now as i32 + d).clamp(0, 100) as u32);
        }
    }

    fn run(&self, p: Part) {
        match p {
            Wifi => self.switch(Kind::Wifi),
            Bluetooth => self.switch(Kind::Bluetooth),
            Dark => {
                let on = !self.shown.borrow().dark;
                sys::set_dark(on);
                if app().cfg().s("look.theme", "auto") != "auto" {
                    let _ = crate::cfg::set("look", "theme", if on { "\"dark\"" } else { "\"light\"" });
                    crate::apply_settings();
                }
                self.read();
                let _ = self.fit();
                return;
            }
            WifiMore | BluetoothMore | More => {
                self.close();
                match p {
                    WifiMore => apps::open("ms-availablenetworks:"),
                    BluetoothMore => apps::open("ms-settings:bluetooth"),
                    _ => drop(crate::bar::win_combo(b'A')), // Windows' own panel
                }
                return;
            }
            Display | Sound => return,
        }
        let _ = self.render();
    }

    fn render(&self) -> Result<()> {
        let a = app();
        let s = a.scale;
        let surf = self.surf.borrow();
        let Some(surf) = surf.as_ref() else { return Ok(()) };
        let now = self.shown.borrow();
        let light = !now.dark;
        let (parts, _) = self.layout();
        let at = |p: Part| parts.iter().find(|i| i.0 == p).map(|i| i.1);
        let big = |r: D2D_RECT_F| rect(r.left * s, r.top * s, r.right * s, r.bottom * s);
        let round = |r: D2D_RECT_F, k: f32| D2D1_ROUNDED_RECT { rect: big(r), radiusX: k * s, radiusY: k * s };
        let outer = a.corner() * 1.3;
        let inner = (outer / s - PAD).max(0.0);
        surf.draw(|rt| unsafe {
            // Windows sends clicks on fully clear pixels to the window below, so the panel is never fully clear.
            rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(0.0, 0.0, surf.w as f32, surf.h as f32), radiusX: outer, radiusY: outer }, &brush(rt, rgba(0.0, 0.0, 0.0, 0.012))?);
            panel_edge(rt, surf.w as f32, surf.h as f32, outer, light)?;
            let ink = brush(rt, a.ink(1.0))?;
            let soft = brush(rt, a.ink(0.58))?;
            let white = brush(rt, rgba(1.0, 1.0, 1.0, 1.0))?;
            let accent = brush(rt, rgba(0.04, 0.48, 1.0, 1.0))?;
            let off = brush(rt, a.ink(0.13))?;
            let warm = brush(rt, a.ink(0.055))?;
            let plate = brush(rt, rgba(1.0, 1.0, 1.0, if light { 0.46 } else { 0.085 }))?;
            let rim = brush(rt, rgba(1.0, 1.0, 1.0, if light { 0.55 } else { 0.10 }))?;
            let name = a.gfx.font(13.0 * s, 600)?;
            let small = a.gfx.font(11.5 * s, 400)?;
            for f in [&name, &small] {
                let dots = a.gfx.dw.CreateEllipsisTrimmingSign(f)?;
                f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &dots)?;
            }
            let icon = |k: f32| a.gfx.icon_font(k * s);
            let tile = |r: D2D_RECT_F| {
                rt.FillRoundedRectangle(&round(r, inner), &plate);
                rt.DrawRoundedRectangle(&round(rect(r.left + 0.5, r.top + 0.5, r.right - 0.5, r.bottom - 0.5), inner - 0.5), &rim, 1.0, None);
            };
            let hot = |p: Part| self.hover.get() == Some(p) || self.pressed.get() == Some(p);
            let button = |p: Part, x: f32, y: f32, r: f32, glyph: &str, on: bool| -> Result<()> {
                let e = D2D1_ELLIPSE { point: windows_numerics::Vector2 { X: x * s, Y: y * s }, radiusX: r * s, radiusY: r * s };
                rt.FillEllipse(&e, if on { &accent } else { &off });
                if hot(p) {
                    rt.FillEllipse(&e, &brush(rt, if on { rgba(1.0, 1.0, 1.0, 0.16) } else { a.ink(0.10) })?);
                }
                text(rt, &icon(r * 1.05)?, glyph, big(rect(x - r, y - r, x + r, y + r)), if on { &white } else { &ink }, Align::Center);
                Ok(())
            };
            // Wi-Fi and Bluetooth
            let (none, waiting) = (Radios::default(), now.radios.is_none());
            let r = now.radios.as_ref().unwrap_or(&none);
            tile(rect(PAD, PAD, PAD + LEFT, PAD + TOP));
            for (p, more, glyph, label, on, detail) in [(Wifi, WifiMore, "\u{E701}", "Wi-Fi", r.wifi, r.network.as_str()), (Bluetooth, BluetoothMore, "\u{E702}", "Bluetooth", r.bluetooth, "")] {
                let (Some(b), Some(m)) = (at(p), at(more)) else { continue };
                let y = (b.top + b.bottom) / 2.0;
                if hot(more) {
                    rt.FillRoundedRectangle(&round(rect(m.left, m.top + 7.0, m.right - 7.0, m.bottom - 7.0), 9.0), &warm);
                }
                button(p, b.left + 26.0, y, 15.0, glyph, on == Some(true))?;
                let state = match on {
                    None if waiting => "",
                    None => "Not available",
                    Some(false) => "Off",
                    Some(true) if detail.is_empty() => "On",
                    Some(true) => detail,
                };
                text(rt, &name, label, big(rect(m.left + 4.0, y - 17.0, m.right - 22.0, y + 1.0)), &ink, Align::Left);
                text(rt, &small, state, big(rect(m.left + 4.0, y, m.right - 22.0, y + 16.0)), &soft, Align::Left);
                text(rt, &icon(9.0)?, "\u{E76C}", big(rect(m.right - 24.0, y - 10.0, m.right - 10.0, y + 10.0)), &soft, Align::Center);
            }
            // dark mode
            if let Some(d) = at(Dark) {
                tile(d);
                let x = (d.left + d.right) / 2.0;
                button(Dark, x, d.top + 37.0, 20.0, "\u{E708}", now.dark)?;
                text(rt, &name, "Dark Mode", big(rect(d.left, d.top + 63.0, d.right, d.top + 81.0)), &ink, Align::Center);
                text(rt, &small, if now.dark { "On" } else { "Off" }, big(rect(d.left, d.top + 80.0, d.right, d.top + 96.0)), &soft, Align::Center);
            }
            // sliders
            let sound = now.sound.unwrap_or_default();
            let level = if sound.1 { 0 } else { sound.0 };
            for (p, label, v, low, high) in [
                (Display, "Display", now.screen.unwrap_or(0), "\u{EC8A}", "\u{E706}"),
                (Sound, "Sound", level, if level == 0 { "\u{E74F}" } else { "\u{E992}" }, "\u{E995}"),
            ] {
                let Some(t) = at(p) else { continue };
                tile(t);
                let y = t.bottom - 20.0;
                text(rt, &name, label, big(rect(t.left + 13.0, t.top + 8.0, t.right - 60.0, t.top + 27.0)), &ink, Align::Left);
                let note = if p == Sound && sound.1 { "Muted".into() } else { format!("{v}%") };
                text(rt, &small, &note, big(rect(t.right - 80.0, t.top + 8.0, t.right - 13.0, t.top + 27.0)), &soft, Align::Right);
                text(rt, &icon(13.0)?, low, big(rect(t.left + 10.0, y - 10.0, t.left + 28.0, y + 10.0)), &soft, Align::Center);
                text(rt, &icon(15.0)?, high, big(rect(t.right - 29.0, y - 10.0, t.right - 9.0, y + 10.0)), &soft, Align::Center);
                let (l, r) = (t.left + TRACK, t.right - TRACK);
                let x = l + KNOB / 2.0 + (r - l - KNOB) * v as f32 / 100.0;
                rt.FillRoundedRectangle(&round(rect(l, y - 3.0, r, y + 3.0), 3.0), &off);
                rt.FillRoundedRectangle(&round(rect(l, y - 3.0, x, y + 3.0), 3.0), &accent);
                let grow = if hot(p) { 1.0 } else { 0.0 };
                let knob = |o: f32, d: f32| round(rect(x - KNOB / 2.0 - o, y - 8.0 - o + d, x + KNOB / 2.0 + o, y + 8.0 + o + d), 8.0 + o);
                rt.FillRoundedRectangle(&knob(grow + 1.0, 1.0), &brush(rt, rgba(0.0, 0.0, 0.0, 0.10))?);
                rt.FillRoundedRectangle(&knob(grow + 0.4, 0.4), &brush(rt, rgba(0.0, 0.0, 0.0, 0.16))?);
                rt.FillRoundedRectangle(&knob(grow, 0.0), &white);
            }
            if let Some(m) = at(More) {
                if hot(More) {
                    rt.FillRoundedRectangle(&round(m, 8.0), &warm);
                }
                text(rt, &small, "Windows Quick Settings...", big(m), &soft, Align::Center);
            }
            if let Some(f) = self.focus.get().and_then(at) {
                rt.DrawRoundedRectangle(&round(rect(f.left + 2.0, f.top + 2.0, f.right - 2.0, f.bottom - 2.0), 10.0), &accent, 2.0 * s, None);
            }
            Ok(())
        })?;
        let (x, y) = self.pos.get();
        surf.present(x, y, 255)
    }

    fn hit(&self, l: LPARAM) -> (Option<Part>, f32) {
        self.part_at(lo(l), hi(l))
    }

    fn part_at(&self, x: i32, y: i32) -> (Option<Part>, f32) {
        let s = app().scale;
        let (x, y) = (x as f32 / s, y as f32 / s);
        let p = self.layout().0.into_iter().find(|(p, r)| x >= r.left && x < r.right && y >= if p.slides() { r.bottom - 36.0 } else { r.top } && y < r.bottom);
        (p.map(|p| p.0), x)
    }

    fn drag(&self, p: Part, x: f32) {
        if let Some(t) = self.layout().0.iter().find(|i| i.0 == p) {
            self.set(p, value(x, &t.1));
        }
    }

    fn key(&self, k: VIRTUAL_KEY) -> bool {
        let parts = self.layout().0;
        let i = parts.iter().position(|p| Some(p.0) == self.focus.get());
        let back = k == VK_UP || k == VK_LEFT || k == VK_TAB && unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
        match (k, self.focus.get()) {
            (VK_ESCAPE, _) => self.close(),
            (VK_LEFT | VK_RIGHT, Some(p)) if p.slides() => self.step(p, if back { -5 } else { 5 }),
            (VK_SPACE | VK_RETURN, Some(p)) => self.run(p),
            (VK_TAB | VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT, _) => {
                let n = parts.len();
                let i = match i {
                    Some(i) => (i + if back { n - 1 } else { 1 }) % n,
                    None if back => n - 1,
                    None => 0,
                };
                self.focus.set(Some(parts[i].0));
                let _ = self.render();
            }
            _ => return false,
        }
        true
    }

    /// Positions on the screen and the current state, for the tests.
    pub fn describe(&self) -> String {
        let s = app().scale;
        let (x, y) = self.pos.get();
        let now = self.shown.borrow();
        let mut t = format!(
            "open={} waiting={} dark={} screen={:?} sound={:?} radios={:?} focus={:?}\n",
            self.open.get(), self.waiting.get(), now.dark, now.screen, now.sound, now.radios, self.focus.get()
        );
        for (p, r) in self.layout().0 {
            t += &format!("{p:?} {} {} {} {}\n", x + (r.left * s) as i32, y + (r.top * s) as i32, x + (r.right * s) as i32, y + (r.bottom * s) as i32);
        }
        t
    }
}

impl Win for Control {
    fn msg(&self, h: HWND, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        match m {
            WM_ACTIVATE if w.0 & 0xffff == 0 => self.close(),
            WM_MOUSEMOVE => {
                let (p, x) = self.hit(l);
                if let Some(s) = self.pressed.get().filter(|p| p.slides()) {
                    self.drag(s, x);
                } else if self.hover.replace(p) != p || self.focus.take().is_some() {
                    let _ = self.render();
                    unsafe {
                        let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 });
                    }
                }
            }
            WM_MOUSELEAVE => {
                if self.hover.take().is_some() {
                    let _ = self.render();
                }
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let (p, x) = self.hit(l);
                self.pressed.set(p);
                if let Some(p) = p.filter(|p| p.slides()) {
                    unsafe { SetCapture(h) };
                    self.drag(p, x);
                }
            }
            WM_LBUTTONUP => {
                let was = self.pressed.take();
                if was.is_some_and(Part::slides) {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    let _ = self.render();
                } else if let Some(p) = was.filter(|p| self.hit(l).0 == Some(*p)) {
                    self.run(p);
                }
            }
            WM_CAPTURECHANGED => self.pressed.set(None),
            WM_MOUSEWHEEL => {
                let (x, y) = self.pos.get(); // the wheel reports a place on the screen
                if let Some(p) = self.part_at(lo(l) - x, hi(l) - y).0.filter(|p| p.slides()) {
                    self.step(p, if (w.0 >> 16) as i16 > 0 { 4 } else { -4 });
                }
            }
            WM_KEYDOWN => return self.key(VIRTUAL_KEY(w.0 as u16)).then_some(LRESULT(0)),
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_do_not_overlap() {
        for (screen, sound) in [(true, true), (true, false), (false, true), (false, false)] {
            let (v, h) = layout(screen, sound);
            assert_eq!(v.len(), 6 + screen as usize + sound as usize);
            for (i, (p, a)) in v.iter().enumerate() {
                assert!(a.left >= 0.0 && a.right <= W && a.top >= 0.0 && a.bottom <= h, "{p:?} is outside");
                for (q, b) in &v[i + 1..] {
                    assert!(a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top, "{p:?} overlaps {q:?}");
                }
            }
        }
    }

    #[test]
    fn sliders_reach_both_ends() {
        let t = rect(PAD, 0.0, W - PAD, SLIDER);
        assert_eq!((value(0.0, &t), value(W / 2.0, &t), value(W, &t)), (0, 50, 100));
        let all: std::collections::HashSet<u32> = (0..2 * W as i32).map(|x| value(x as f32 / 2.0, &t)).collect();
        assert_eq!(all.len(), 101, "every percent can be chosen");
    }
}
