//! Notification Center: notifications in stacks per app and a calendar, each on its own piece of glass at the right.
use crate::{
    app::{App, app},
    apps,
    dates::{self, Month},
    gfx::*,
    glass::{Compose, Glass},
    icons::{Icons, LOADED},
    notes::{self, Note},
    pace::Pace,
    win::*,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Instant,
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Direct2D::{Common::*, *},
        System::SystemInformation::GetLocalTime,
        UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::*,
};
use windows_numerics::{Matrix3x2, Vector2};

const STEP: u32 = WM_APP + 2; // the next screen refresh, see pace.rs
const WAIT: usize = 1; // timer: show the panel even if Windows has not answered yet

#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    Clear,
    Spread(usize),  // opens the stack this notification lies on
    Go(usize),      // opens the app it came from
    Drop(usize),    // clears it
    DropAll(usize), // clears all of its app
    Less,
    More,
    Prev,
    Today,
    Next,
    Settings,
    Windows,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum What {
    Head,
    Empty,
    Note { i: usize, of: usize, lines: u32 }, // `of` notifications lie on this stack
    App(usize),                               // title above the notifications of an opened stack
    More(usize),
    Month,
    Foot,
}

struct Card {
    what: What,
    r: D2D_RECT_F,
    stack: usize, // edges that show below the card
}

pub struct Center {
    hwnd: HWND,
    glass: Glass,
    pace: Pace,
    icons: Icons,
    surf: RefCell<Option<Surface>>,
    cards: RefCell<Vec<Card>>,
    notes: RefCell<Option<Option<Vec<Note>>>>, // not known yet, not allowed, or the list
    stack: RefCell<String>,                    // app whose stack is open
    all: Cell<bool>,
    sure: Cell<bool>, // "Clear All" was clicked once
    month: Cell<i32>, // from this month
    scroll: Cell<f32>,
    tall: Cell<f32>, // height of everything
    view: Cell<f32>, // height that fits on the screen
    pos: Cell<(i32, i32)>,
    slide: Cell<f32>, // 0 = beyond the edge of the screen, 1 = in place
    last: Cell<Instant>,
    hover: Cell<Option<Act>>,
    pressed: Cell<Option<Act>>,
    asked: Cell<usize>,
    waiting: Cell<bool>,
    pub open: Cell<bool>,
}

const W: f32 = 356.0; // with a margin of 8 on both sides
const M: f32 = 8.0;
const GAP: f32 = 8.0;
const FEW: usize = 4; // stacks shown at first, so the calendar stays in sight
const ROW: f32 = 27.0; // one week

/// Newest first, and all notifications of an app together, where its newest one is. Returns the size of each stack.
fn stacks(v: &mut [Note]) -> Vec<(usize, usize)> {
    v.sort_by_key(|n| std::cmp::Reverse(n.time));
    let mut order: Vec<String> = vec![];
    for n in v.iter() {
        if !order.contains(&n.app) {
            order.push(n.app.clone());
        }
    }
    v.sort_by_key(|n| order.iter().position(|a| *a == n.app)); // keeps the order within an app
    let mut s: Vec<(usize, usize)> = vec![];
    for (i, n) in v.iter().enumerate() {
        match s.last_mut() {
            Some(l) if v[l.0].app == n.app => l.1 += 1,
            _ => s.push((i, 1)),
        }
    }
    s
}

/// Where everything is, before scaling and scrolling, and the height of it all.
fn layout(v: Option<&[Note]>, sizes: &[(usize, usize)], open: &str, all: bool, lines: impl Fn(usize) -> u32) -> (Vec<Card>, f32) {
    let mut c = vec![];
    let mut y = M;
    let mut add = |what, h: f32, stack: usize| {
        c.push(Card { what, r: rect(M, y, W - M, y + h), stack });
        y += h + 6.0 * stack as f32 + GAP;
    };
    match v {
        Some(v) if !v.is_empty() => {
            add(What::Head, 32.0, 0);
            let tall = |n: u32| 40.0 + 16.0 * n.max(1) as f32;
            let shown = if all || sizes.len() == FEW + 1 { sizes.len() } else { sizes.len().min(FEW) };
            for &(i, of) in &sizes[..shown] {
                if of > 1 && v[i].app == open {
                    add(What::App(i), 30.0, 0);
                    (i..i + of).for_each(|i| add(What::Note { i, of: 1, lines: lines(i) }, tall(lines(i)), 0));
                } else {
                    add(What::Note { i, of, lines: lines(i) }, tall(lines(i)), (of - 1).min(2));
                }
            }
            if shown < sizes.len() {
                add(What::More(sizes.len() - shown), 30.0, 0);
            }
        }
        _ => add(What::Empty, 44.0, 0),
    }
    add(What::Month, 86.0 + 6.0 * ROW, 0);
    add(What::Foot, 30.0, 0);
    (c, y - GAP + M)
}

/// The places on a card that can be clicked. The first one that fits counts.
fn spots(c: &Card) -> Vec<(Act, D2D_RECT_F)> {
    let r = c.r;
    let cross = |a| (a, rect(r.left - 6.0, r.top - 6.0, r.left + 17.0, r.top + 17.0));
    match c.what {
        What::Head => vec![(Act::Clear, rect(r.right - 120.0, r.top, r.right, r.bottom))],
        What::Note { i, of: 1, .. } => vec![cross(Act::Drop(i)), (Act::Go(i), r)],
        What::Note { i, .. } => vec![cross(Act::DropAll(i)), (Act::Spread(i), r)],
        What::App(i) => vec![cross(Act::DropAll(i)), (Act::Less, r)],
        What::More(_) => vec![(Act::More, r)],
        What::Month => vec![
            (Act::Prev, rect(r.right - 80.0, r.top + 12.0, r.right - 52.0, r.top + 40.0)),
            (Act::Next, rect(r.right - 38.0, r.top + 12.0, r.right - 10.0, r.top + 40.0)),
            (Act::Today, rect(r.left, r.top + 6.0, r.right - 90.0, r.top + 50.0)),
        ],
        What::Foot => {
            let m = (r.left + r.right) / 2.0;
            vec![(Act::Settings, rect(r.left, r.top, m, r.bottom)), (Act::Windows, rect(m, r.top, r.right, r.bottom))]
        }
        What::Empty => vec![],
    }
}

/// A colour without glass, for small things that lie on top of a card.
fn solid(light: bool) -> D2D1_COLOR_F {
    if light { rgba(0.93, 0.93, 0.95, 0.97) } else { rgba(0.27, 0.27, 0.30, 0.97) }
}

fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

impl Center {
    pub fn new(c: &Compose) -> Result<Rc<Self>> {
        let hwnd = create(w!("mac-shell center"), true)?;
        let m = Rc::new(Self {
            hwnd,
            glass: Glass::new(c)?,
            pace: Pace::new(hwnd, STEP),
            icons: Icons::new(hwnd),
            surf: Default::default(),
            cards: Default::default(),
            notes: Default::default(),
            stack: Default::default(),
            all: Default::default(),
            sure: Default::default(),
            month: Default::default(),
            scroll: Default::default(),
            tall: Default::default(),
            view: Default::default(),
            pos: Default::default(),
            slide: Default::default(),
            last: Cell::new(Instant::now()),
            hover: Default::default(),
            pressed: Default::default(),
            asked: Default::default(),
            waiting: Default::default(),
            open: Default::default(),
        });
        attach(m.hwnd, m.clone());
        Ok(m)
    }

    /// Opens below the bar, at the right edge of the screen.
    pub fn show(&self, top: i32) -> Result<()> {
        let a = app();
        self.hide(); // in case it is still sliding away
        self.pos.set((a.sw - (W * a.scale).ceil() as i32, top - (M * a.scale) as i32));
        self.open.set(true);
        self.fit()?;
        self.glass.show(true);
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetWindowPos(self.glass.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            let _ = SetForegroundWindow(self.hwnd);
            SetTimer(Some(self.hwnd), WAIT, 250, None);
        }
        self.ask(vec![]);
        Ok(())
    }

    fn go(&self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), WAIT);
        }
        self.last.set(Instant::now());
        self.pace.set(true);
    }

    pub fn close(&self) {
        if self.open.replace(false) {
            self.go();
            unsafe {
                let _ = PostMessageW(Some(app().main), crate::REFRESH, WPARAM(0), LPARAM(0)); // the bar unmarks the clock
            }
        }
    }

    /// Off the screen, and everything it held is free again.
    fn hide(&self) {
        self.pace.set(false);
        self.glass.show(false);
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        *self.surf.borrow_mut() = None;
        *self.notes.borrow_mut() = None;
        self.cards.borrow_mut().clear();
        self.stack.borrow_mut().clear();
        self.icons.clear();
        self.slide.set(0.0);
        self.scroll.set(0.0);
        self.month.set(0);
        for c in [&self.all, &self.sure, &self.waiting] {
            c.set(false);
        }
        self.hover.set(None);
        self.pressed.set(None);
    }

    fn step(&self) {
        self.pace.done(); // first, so that no way out of here can forget it
        let t = self.last.replace(Instant::now()).elapsed().as_secs_f32();
        let s = if self.open.get() { self.slide.get() + t / 0.26 } else { self.slide.get() - t / 0.18 };
        self.slide.set(s.clamp(0.0, 1.0));
        if s <= 0.0 && !self.open.get() {
            return self.hide();
        }
        if s >= 1.0 {
            self.pace.set(false);
        }
        if let Some(f) = self.surf.borrow().as_ref() {
            let _ = f.present(self.x(), self.pos.get().1, 255);
        }
        let _ = self.glass.go(self.x(), self.pos.get().1);
    }

    fn x(&self) -> i32 {
        self.pos.get().0 + ((1.0 - ease(self.slide.get())) * W * app().scale) as i32
    }

    /// Called every two seconds, and when Windows changes its colours.
    pub fn refresh(&self, look: bool) {
        if self.open.get() {
            if look {
                self.icons.renew();
                let _ = self.fit();
            }
            if !self.waiting.get() {
                self.ask(vec![]);
            }
        }
    }

    fn ask(&self, remove: Vec<u32>) {
        self.asked.set(self.asked.get() + 1);
        self.waiting.set(true);
        notes::ask(app().main, self.asked.get(), remove);
    }

    /// Windows answered. Only the answer to the last question counts.
    pub fn notes(&self, (ask, mut v): notes::Answer) {
        if ask != self.asked.get() || !self.open.get() {
            return;
        }
        self.waiting.set(false);
        if let Some(v) = v.as_mut() {
            stacks(v);
        }
        let new = Some(v);
        if *self.notes.borrow() != new {
            *self.notes.borrow_mut() = new;
            self.hover.set(None);
        }
        let _ = self.fit(); // the times change too
        if self.slide.get() == 0.0 {
            self.go();
        }
    }

    /// Works out where everything goes, makes the window that large and draws it.
    fn fit(&self) -> Result<()> {
        let a = app();
        let s = a.scale;
        {
            let mut notes = self.notes.borrow_mut();
            let v = notes.as_mut().and_then(|n| n.as_mut());
            let sizes = v.map(|v| stacks(v)).unwrap_or_default();
            let v = notes.as_ref().and_then(|n| n.as_deref());
            let small = a.gfx.font_cut(12.5, 400)?;
            let lines = |i: usize| v.map_or(1, |v| line_count(&a.gfx, &small, &v[i].body, W - 2.0 * M - 72.0).min(2));
            let (cards, tall) = layout(v, &sizes, &self.stack.borrow(), self.all.get(), lines);
            for c in &cards {
                if let (What::Note { i, .. } | What::App(i), Some(v)) = (c.what, v) {
                    self.icons.want(&v[i].app, (36.0 * s) as i32);
                }
            }
            *self.cards.borrow_mut() = cards;
            self.tall.set(tall);
        }
        let room = (a.sh - self.pos.get().1) as f32 / s;
        self.view.set(self.tall.get().min(room));
        self.scroll.set(self.scroll.get().clamp(0.0, self.tall.get() - self.view.get()));
        let (w, h) = ((W * s).ceil() as i32, (self.view.get() * s).ceil() as i32);
        if self.surf.borrow().as_ref().is_none_or(|f| (f.w, f.h) != (w, h)) {
            *self.surf.borrow_mut() = Some(Surface::new(&a.gfx, self.hwnd, w, h)?);
        }
        a.tint(&self.glass, 1.0)?;
        self.glass.place(self.x(), self.pos.get().1, w, h, 0.0)?;
        self.render()
    }

    fn render(&self) -> Result<()> {
        let a = app();
        let s = a.scale;
        let surf = self.surf.borrow();
        let Some(surf) = surf.as_ref() else { return Ok(()) };
        let light = a.light();
        let all = self.notes.borrow();
        let none = vec![];
        let v = all.as_ref().and_then(|n| n.as_ref()).unwrap_or(&none);
        let cards = self.cards.borrow();
        let up = self.scroll.get();
        let curve = |r: &D2D_RECT_F| (a.corner()).min((r.bottom - r.top) * s / 2.0);
        // glass: the edges of a stack first, so the card itself lies on top of them
        let mut panes = vec![];
        for c in &*cards {
            for k in (0..=c.stack).rev() {
                let (i, d) = (9.0 * k as f32, 6.0 * k as f32);
                let top = if k == 0 { c.r.top } else { c.r.bottom - 30.0 };
                panes.push((rect((c.r.left + i) * s, (top - up) * s, (c.r.right - i) * s, (c.r.bottom + d - up) * s), curve(&c.r).min((c.r.bottom + d - top) * s / 2.0)));
            }
        }
        self.glass.panes(&panes, self.tall.get() > self.view.get())?;
        let name = a.gfx.font_cut(13.0 * s, 600)?;
        let small = a.gfx.font_cut(12.5 * s, 400)?;
        let time = a.gfx.font(11.5 * s, 400)?;
        surf.draw(|rt| unsafe {
            let ink = brush(rt, a.ink(1.0))?;
            let soft = brush(rt, a.ink(0.62))?;
            let warm = brush(rt, a.ink(0.07))?;
            let hit = brush(rt, rgba(0.0, 0.0, 0.0, 0.012))?; // fully clear pixels would let clicks through
            let red = brush(rt, rgba(1.0, 0.27, 0.23, 1.0))?;
            let white = brush(rt, rgba(1.0, 1.0, 1.0, 1.0))?;
            let hot = |x: Act| self.hover.get() == Some(x);
            let icon = |k: f32| a.gfx.icon_font(k * s);
            for c in &*cards {
                let r = c.r;
                if r.bottom + 14.0 < up || r.top - 8.0 > up + self.view.get() {
                    continue;
                }
                let (w, h) = ((r.right - r.left) * s, (r.bottom - r.top) * s);
                rt.SetTransform(&Matrix3x2::translation((r.left * s).round(), ((r.top - up) * s).round()));
                let big = |l: f32, t: f32, r: f32, b: f32| rect(l * s, t * s, r * s, b * s);
                let round = |r: D2D_RECT_F, k: f32| D2D1_ROUNDED_RECT { rect: r, radiusX: k, radiusY: k };
                for k in (1..=c.stack).rev() {
                    let (i, d) = (9.0 * k as f32 * s, 6.0 * k as f32 * s);
                    rt.PushAxisAlignedClip(&rect(0.0, h + d - 6.0 * s, w, h + d + 1.0), D2D1_ANTIALIAS_MODE_ALIASED);
                    let e = rect(i + 0.5, 0.5, w - i - 0.5, h + d - 0.5);
                    rt.FillRoundedRectangle(&round(e, curve(&r)), &brush(rt, rgba(0.0, 0.0, 0.0, if light { 0.05 } else { 0.12 } * k as f32))?);
                    rt.DrawRoundedRectangle(&round(e, curve(&r)), &brush(rt, rgba(1.0, 1.0, 1.0, if light { 0.55 } else { 0.2 }))?, 1.0, None);
                    rt.PopAxisAlignedClip();
                }
                rt.FillRoundedRectangle(&round(rect(0.0, 0.0, w, h), curve(&r)), &hit);
                panel_edge(rt, w, h, curve(&r), light)?;
                let (w, h) = (w / s, h / s);
                match c.what {
                    What::Head => {
                        text(rt, &name, "Notification Center", big(14.0, 0.0, w - 120.0, h), &ink, Align::Left);
                        if hot(Act::Clear) {
                            rt.FillRoundedRectangle(&round(big(w - 116.0, 5.0, w - 6.0, h - 5.0), 11.0 * s), &warm);
                        }
                        text(rt, &time, if self.sure.get() { "Clear everything?" } else { "Clear All" }, big(w - 114.0, 0.0, w - 14.0, h), if self.sure.get() { &red } else { &soft }, Align::Right);
                    }
                    What::Empty => {
                        let t = match &*all {
                            None => "",
                            Some(None) => "Windows does not share its notifications",
                            _ => "No Notifications",
                        };
                        text(rt, &small, t, big(0.0, 0.0, w, h), &soft, Align::Center);
                    }
                    What::Note { i, of, lines: n } => {
                        let Some(o) = v.get(i) else { continue };
                        if hot(Act::Go(i)) || hot(Act::Spread(i)) {
                            rt.FillRoundedRectangle(&round(rect(0.0, 0.0, w * s, h * s), curve(&r)), &warm);
                        }
                        let t = if o.title.is_empty() { &o.name } else { &o.title };
                        text(rt, &time, &dates::ago(notes::now() - o.time), big(w - 90.0, 10.0, w - 14.0, 28.0), &soft, Align::Right);
                        text(rt, &name, t, big(58.0, 10.0, w - 78.0, 28.0), &ink, Align::Left);
                        let more = if of > 1 { format!("{} more", of - 1) } else { String::new() };
                        let body = if o.body.is_empty() { &o.name } else { &o.body };
                        paragraph(rt, &small, body, big(58.0, 28.5, w - 14.0, 29.5 + 16.0 * n.max(1) as f32), 16.0 * s, &ink);
                        if hot(Act::Spread(i)) {
                            let k = text_width(&a.gfx, &time, &more)? / s + 16.0;
                            rt.FillRoundedRectangle(&round(big(w - k - 8.0, h - 23.0, w - 8.0, h - 5.0), 9.0 * s), &brush(rt, solid(light))?);
                            text(rt, &time, &more, big(w - k - 8.0, h - 23.0, w - 8.0, h - 5.0), &ink, Align::Center);
                        }
                    }
                    What::App(i) => {
                        let Some(o) = v.get(i) else { continue };
                        if hot(Act::Less) {
                            rt.FillRoundedRectangle(&round(rect(0.0, 0.0, w * s, h * s), curve(&r)), &warm);
                        }
                        text(rt, &name, &o.name, big(38.0, 0.0, w - 90.0, h), &ink, Align::Left);
                        text(rt, &time, "Show Less", big(w - 90.0, 0.0, w - 14.0, h), &soft, Align::Right);
                    }
                    What::More(n) => {
                        if hot(Act::More) {
                            rt.FillRoundedRectangle(&round(rect(0.0, 0.0, w * s, h * s), curve(&r)), &warm);
                        }
                        text(rt, &small, &format!("Show {n} More Apps"), big(0.0, 0.0, w, h), &soft, Align::Center);
                    }
                    What::Month => {
                        let t = GetLocalTime();
                        let this = Month { year: t.wYear as i32, month: t.wMonth as i32 };
                        let m = this.add(self.month.get());
                        let today = m == this;
                        text(rt, &a.gfx.font(11.0 * s, 700)?, &dates::name(&t, "dddd, d MMMM").to_uppercase(), big(16.0, 9.0, w - 90.0, 24.0), &red, Align::Left);
                        text(rt, &a.gfx.font(17.0 * s, 650)?, &m.title(), big(16.0, 24.0, w - 90.0, 48.0), &ink, Align::Left);
                        for (x, act, g) in [(w - 66.0, Act::Prev, "\u{E76B}"), (w - 24.0, Act::Next, "\u{E76C}")] {
                            let e = D2D1_ELLIPSE { point: Vector2 { X: x * s, Y: 26.0 * s }, radiusX: 13.0 * s, radiusY: 13.0 * s };
                            rt.FillEllipse(&e, &brush(rt, a.ink(if hot(act) { 0.17 } else { 0.08 }))?);
                            text(rt, &icon(10.0)?, g, big(x - 12.0, 14.0, x + 12.0, 38.0), &ink, Align::Center);
                        }
                        let first = dates::first_day();
                        let col = (w - 20.0) / 7.0;
                        let names = dates::day_names();
                        for i in 0..7 {
                            let x = 10.0 + col * i as f32;
                            text(rt, &time, &names[(first as usize + i) % 7], big(x, 54.0, x + col, 72.0), &soft, Align::Center);
                        }
                        let (day, bold) = (a.gfx.font(12.5 * s, 400)?, a.gfx.font(12.5 * s, 650)?);
                        let faint = brush(rt, a.ink(0.32))?;
                        for (i, (d, own)) in m.page(first).into_iter().enumerate() {
                            let (x, y) = (10.0 + col * (i % 7) as f32, 75.0 + ROW * (i / 7) as f32);
                            let now = today && own && d == t.wDay as i32;
                            if now {
                                let e = D2D1_ELLIPSE { point: Vector2 { X: (x + col / 2.0) * s, Y: (y + ROW / 2.0) * s }, radiusX: 12.5 * s, radiusY: 12.5 * s };
                                rt.FillEllipse(&e, &red);
                            }
                            text(rt, if now { &bold } else { &day }, &d.to_string(), big(x, y, x + col, y + ROW), if now { &white } else if own { &ink } else { &faint }, Align::Center);
                        }
                    }
                    What::Foot => {
                        for (l, act, t) in [(0.0, Act::Settings, "Notification Settings..."), (w / 2.0, Act::Windows, "Windows' Own Panel...")] {
                            if hot(act) {
                                rt.FillRoundedRectangle(&round(big(l + 4.0, 4.0, l + w / 2.0 - 4.0, h - 4.0), 11.0 * s), &warm);
                            }
                            text(rt, &time, t, big(l, 0.0, l + w / 2.0, h), &soft, Align::Center);
                        }
                    }
                }
            }
            rt.SetTransform(&Matrix3x2::identity());
            Ok(())
        })?;
        let to = surf.canvas();
        for c in &*cards {
            let (x, y) = (c.r.left, c.r.top - up);
            match c.what {
                What::Note { i, .. } if i < v.len() => self.icons.paint(&to, &v[i].app, (x + 12.0) * s, (y + (c.r.bottom - c.r.top) / 2.0 - 18.0) * s, 36.0 * s),
                What::App(i) if i < v.len() => self.icons.paint(&to, &v[i].app, (x + 12.0) * s, (y + 6.0) * s, 18.0 * s),
                _ => {}
            }
        }
        // the cross that clears, over the corner of the card under the mouse
        let over = |c: &&Card| spots(c).iter().any(|p| Some(p.0) == self.hover.get());
        let cross = |c: &Card| spots(c).into_iter().map(|p| p.0).find(|p| matches!(p, Act::Drop(_) | Act::DropAll(_)));
        if let Some((c, act)) = cards.iter().find(over).and_then(|c| Some((c, cross(c)?))) {
            let n = (20.0 * s).round();
            let look = light != (self.hover.get() == Some(act)); // the other colour while the mouse is on it
            let p = a.gfx.sprite(n as i32, n as i32, |rt| unsafe {
                let e = D2D1_ELLIPSE { point: Vector2 { X: n / 2.0, Y: n / 2.0 }, radiusX: n / 2.0 - 1.0, radiusY: n / 2.0 - 1.0 };
                rt.FillEllipse(&e, &brush(rt, solid(look))?);
                rt.DrawEllipse(&e, &brush(rt, rgba(0.0, 0.0, 0.0, 0.25))?, 1.0, None);
                text(rt, &a.gfx.icon_font(8.5 * s)?, "\u{E711}", rect(0.0, 0.0, n, n), &brush(rt, App::ink_on(look, 1.0))?, Align::Center);
                Ok(())
            })?;
            to.put(&p, ((c.r.left - 4.0) * s).round(), ((c.r.top - 4.0 - up) * s).round(), n, n);
        }
        surf.present(self.x(), self.pos.get().1, 255)
    }

    fn at(&self, l: LPARAM) -> Option<Act> {
        let s = app().scale;
        let (x, y) = (lo(l) as f32 / s, hi(l) as f32 / s + self.scroll.get());
        self.cards.borrow().iter().flat_map(spots).find(|(_, r)| x >= r.left && x < r.right && y >= r.top && y < r.bottom).map(|p| p.0)
    }

    fn run(&self, act: Act) {
        let note = |i: usize| self.notes.borrow().as_ref()?.as_ref()?.get(i).cloned();
        let same = |app: &str| -> Vec<u32> { self.notes.borrow().iter().flatten().flatten().filter(|n| n.app == app).map(|n| n.id).collect() };
        let sure = self.sure.take();
        match act {
            Act::Clear if sure => {
                let all = self.notes.borrow().iter().flatten().flatten().map(|n| n.id).collect(); // let go of the list before changing it
                return self.remove(all);
            }
            Act::Clear => self.sure.set(true),
            Act::Drop(i) => return self.remove(note(i).map(|n| n.id).into_iter().collect()),
            Act::DropAll(i) => return self.remove(note(i).map(|n| same(&n.app)).unwrap_or_default()),
            Act::Spread(i) => *self.stack.borrow_mut() = note(i).unwrap_or_default().app,
            Act::Go(i) => {
                let (a, Some(n)) = (app(), note(i)) else { return };
                let open = apps::windows().into_iter().find(|h| a.entry(*h).is_some_and(|e| e.id.eq_ignore_ascii_case(&n.app)));
                if open.is_none() && a.catalog.borrow().by_id(&n.app).is_none() {
                    return; // a part of Windows without a program to open
                }
                self.remove(vec![n.id]);
                self.close();
                match open {
                    Some(h) => apps::activate(h),
                    None => apps::open(&n.app),
                }
                return;
            }
            Act::Less => self.stack.borrow_mut().clear(),
            Act::More => self.all.set(true),
            Act::Prev => self.month.set(self.month.get() - 1),
            Act::Next => self.month.set(self.month.get() + 1),
            Act::Today => self.month.set(0),
            Act::Settings | Act::Windows => {
                self.close();
                match act {
                    Act::Settings => apps::open("ms-settings:notifications"),
                    _ => drop(crate::bar::win_combo(b'N')),
                }
                return;
            }
        }
        let _ = self.fit();
    }

    fn remove(&self, ids: Vec<u32>) {
        for n in self.notes.borrow_mut().iter_mut().flatten() {
            n.retain(|n| !ids.contains(&n.id)); // gone from sight at once
        }
        self.hover.set(None);
        let _ = self.fit();
        self.ask(ids);
    }

    fn wheel(&self, d: f32) {
        let to = (self.scroll.get() - d).clamp(0.0, (self.tall.get() - self.view.get()).max(0.0));
        if self.scroll.replace(to) != to {
            let _ = self.render();
        }
    }

    /// Positions and numbers for the tests. Never what a notification says.
    pub fn describe(&self) -> String {
        let s = app().scale;
        let (x, y) = (self.x(), self.pos.get().1);
        let mut t = format!(
            "open={} waiting={} slide={:.2} notes={} month={} scroll={} tall={} view={} sure={}\n",
            self.open.get(), self.waiting.get(), self.slide.get(),
            self.notes.borrow().as_ref().map_or("?".into(), |n| n.as_ref().map_or("refused".into(), |n| n.len().to_string())),
            self.month.get(), self.scroll.get(), self.tall.get(), self.view.get(), self.sure.get()
        );
        for c in &*self.cards.borrow() {
            for (a, r) in spots(c) {
                let v = |a: f32| (a * s) as i32;
                let app = match a {
                    Act::Drop(i) | Act::DropAll(i) | Act::Go(i) | Act::Spread(i) => self.notes.borrow().iter().flatten().flatten().nth(i).map(|n| n.app.replace(' ', "_")),
                    _ => None,
                };
                let name = format!("{a:?}").replace('(', " ").replace(')', "");
                t += &format!("{name} {} {} {} {} {}\n", x + v(r.left), y + v(r.top - self.scroll.get()), x + v(r.right), y + v(r.bottom - self.scroll.get()), app.unwrap_or_default());
            }
        }
        t
    }
}

impl Win for Center {
    fn msg(&self, h: HWND, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        match m {
            STEP => self.step(),
            LOADED => {
                self.icons.loaded(l);
                let _ = self.render();
            }
            WM_TIMER if w.0 == WAIT => self.go(),
            WM_ACTIVATE if w.0 & 0xffff == 0 => self.close(),
            WM_MOUSEMOVE => {
                let p = self.at(l);
                if self.hover.replace(p) != p {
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
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => self.pressed.set(self.at(l)),
            WM_LBUTTONUP => {
                if let Some(p) = self.pressed.take().filter(|p| self.at(l) == Some(*p)) {
                    self.run(p);
                }
            }
            WM_MOUSEWHEEL => self.wheel((w.0 >> 16) as i16 as f32 / 120.0 * 60.0),
            WM_KEYDOWN => match VIRTUAL_KEY(w.0 as u16) {
                VK_ESCAPE => self.close(),
                VK_LEFT => self.run(Act::Prev),
                VK_RIGHT => self.run(Act::Next),
                VK_UP => self.wheel(60.0),
                VK_DOWN => self.wheel(-60.0),
                _ => return None,
            },
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(app: &str, id: u32, time: i64) -> Note {
        Note { app: app.into(), id, time, ..Default::default() }
    }

    #[test]
    fn notifications_are_stacked_by_app_newest_first() {
        let mut v = vec![note("a", 1, 10), note("b", 2, 50), note("a", 3, 90), note("c", 4, 20), note("b", 5, 40)];
        let s = stacks(&mut v);
        assert_eq!(v.iter().map(|n| n.id).collect::<Vec<_>>(), [3, 1, 2, 5, 4]);
        assert_eq!(s, [(0, 2), (2, 2), (4, 1)]);
        assert_eq!(stacks(&mut v), s, "sorting again changes nothing");
        assert_eq!(stacks(&mut []), []);
    }

    #[test]
    fn cards_never_overlap_and_every_notification_can_be_reached() {
        for apps in 0..9u32 {
            let mut v: Vec<Note> = (0..apps * 3).map(|i| note(&format!("{}", i % apps.max(1)), i, i as i64)).collect();
            let sizes = stacks(&mut v);
            for (open, all) in [("", false), ("", true), ("0", true)] {
                let (cards, tall) = layout(Some(&v), &sizes, open, all, |i| 1 + i as u32 % 2);
                for (a, b) in cards.iter().zip(&cards[1..]) {
                    assert!(a.r.bottom + 6.0 * a.stack as f32 + GAP <= b.r.top + 0.01);
                }
                assert!(cards.iter().all(|c| c.r.left >= M && c.r.right <= W - M && c.r.bottom <= tall));
                let seen: usize = cards.iter().map(|c| if let What::Note { of, .. } = c.what { of } else { 0 }).sum();
                let hidden: usize = cards.iter().map(|c| if let What::More(n) = c.what { 3 * n } else { 0 }).sum();
                assert_eq!(seen + hidden, v.len());
                assert!(!all || hidden == 0);
                assert!(cards.iter().any(|c| c.what == What::Month));
            }
        }
    }
}
