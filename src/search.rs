//! The search window: a glass pill that grows into a result list, or into a grid of all apps.
use crate::{
    app::app,
    apps,
    find::{self, Found},
    gfx::*,
    glass::Glass,
    icons::{self, Icons},
    win::*,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::mpsc::{Sender, channel},
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Direct2D::*,
        System::{DataExchange::*, Memory::*},
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::*,
};
use windows_numerics::Matrix3x2;

const FILES: u32 = WM_APP + 2;
const COLS: usize = 7;

#[derive(Clone, PartialEq, Debug)]
enum Do {
    Open(String),
    Copy(String),
}

#[derive(Clone, Debug)]
struct Hit {
    title: String,
    detail: String,
    icon: String,  // app or file icon
    glyph: &'static str, // or a symbol
    act: Do,
}

pub struct Search {
    pub hwnd: HWND,
    glass: Glass,
    surf: RefCell<Option<Surface>>,
    icons: Icons,
    typed: RefCell<Vec<char>>,
    caret: Cell<usize>,
    hits: RefCell<Vec<Hit>>,
    files: RefCell<Vec<Hit>>,
    sel: Cell<usize>,
    grid: Cell<bool>,
    scroll: Cell<usize>, // first visible row of the grid
    pub open: Cell<bool>,
    turn: Cell<u32>,
    ask: RefCell<Option<Sender<(u32, String)>>>,
    boxes: RefCell<Vec<(f32, f32, f32, f32, usize)>>,
}

impl Search {
    pub fn new(c: &crate::glass::Compose) -> Result<Rc<Self>> {
        let hwnd = create(w!("mac-shell search"), true)?;
        let s = Rc::new(Self {
            hwnd,
            glass: Glass::new(c)?,
            surf: Default::default(),
            icons: Icons::new(hwnd),
            typed: Default::default(),
            caret: Default::default(),
            hits: Default::default(),
            files: Default::default(),
            sel: Default::default(),
            grid: Default::default(),
            scroll: Default::default(),
            open: Default::default(),
            turn: Default::default(),
            ask: Default::default(),
            boxes: Default::default(),
        });
        attach(hwnd, s.clone());
        Ok(s)
    }

    pub fn toggle(&self, grid: bool) -> Result<()> {
        if self.open.get() {
            self.close();
            if self.grid.get() == grid {
                return Ok(()); // asked for the same thing again: just close it
            }
        }
        let a = app();
        a.menu().close();
        self.typed.borrow_mut().clear();
        self.caret.set(0);
        self.files.borrow_mut().clear();
        self.grid.set(grid);
        self.scroll.set(0);
        let (w, h) = ((740.0 * a.scale) as i32, (560.0 * a.scale) as i32);
        let (x, y) = ((a.sw - w) / 2, (a.sh as f32 * 0.19) as i32);
        *self.surf.borrow_mut() = Some(Surface::new(&a.gfx, self.hwnd, w, h)?);
        self.glass.place(x, y, w, h, 0.0)?;
        a.tint(&self.glass, 1.0)?;
        self.open.set(true);
        self.update()?;
        self.glass.show(true);
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            for h in [self.glass.hwnd, self.hwnd] {
                let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            let _ = SetForegroundWindow(self.hwnd);
        }
        Ok(())
    }

    pub fn close(&self) {
        if self.open.replace(false) {
            self.glass.show(false);
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            // Give everything back while closed: pixels, icons and the file search connection.
            *self.surf.borrow_mut() = None;
            self.icons.clear();
            self.hits.borrow_mut().clear();
            *self.ask.borrow_mut() = None;
        }
    }

    fn text(&self) -> String {
        self.typed.borrow().iter().collect()
    }

    /// Finds everything again after the text changed.
    fn update(&self) -> Result<()> {
        let (a, q) = (app(), self.text());
        let c = a.cfg();
        let cat = a.catalog.borrow().clone();
        let mut hits = vec![];
        let hit = |t: &str, d: &str, icon: &str| Hit { title: t.into(), detail: d.into(), icon: icon.into(), glyph: "", act: Do::Open(icon.into()) };
        if self.grid.get() {
            hits = cat.list.iter().filter(|e| q.trim().is_empty() || find::score(&e.name, &q) > 0).map(|e| hit(&e.name, "", &e.id)).collect();
        } else if !q.trim().is_empty() {
            if let Some(v) = find::calc(&q) {
                let v = find::pretty(v);
                hits.push(Hit { title: v.clone(), detail: "Press Enter to copy".into(), icon: String::new(), glyph: "\u{E8EF}", act: Do::Copy(v) });
            }
            // Apps kept in the dock win against equally good matches.
            let pins = crate::dock::pins();
            let kept = |id: &str| pins.iter().any(|p| p.eq_ignore_ascii_case(id)) as u32 * 25;
            let mut found: Vec<(u32, Hit)> = cat
                .list
                .iter()
                .map(|e| match find::score(&e.name, &q) {
                    0 => (0, hit(&e.name, "App", &e.id)),
                    n => (n + kept(&e.id), hit(&e.name, "App", &e.id)),
                })
                .collect();
            found.extend(find::SETTINGS.iter().map(|s| {
                let h = Hit { title: s.0.into(), detail: "Settings".into(), icon: String::new(), glyph: "\u{E713}", act: Do::Open(s.1.into()) };
                (find::score(s.0, &q).saturating_sub(20), h)
            }));
            found.retain(|f| f.0 > 0);
            found.sort_by_key(|f| std::cmp::Reverse(f.0));
            // Weak letter-by-letter matches are only useful when there is nothing better.
            if found.first().is_some_and(|f| f.0 >= 300) {
                found.retain(|f| f.0 >= 300);
            }
            hits.extend(found.into_iter().take(5).map(|f| f.1));
            hits.extend(self.files.borrow().iter().cloned());
            if c.b("search.web", true) {
                let url = c.s("search.web_address", "https://www.google.com/search?q=") + &find::encode(q.trim());
                hits.push(Hit { title: format!("Search the web for \"{}\"", q.trim()), detail: String::new(), icon: String::new(), glyph: "\u{E774}", act: Do::Open(url) });
            }
        }
        *self.hits.borrow_mut() = hits;
        self.sel.set(0);
        self.render()
    }

    fn typed_changed(&self) {
        self.scroll.set(0);
        self.files.borrow_mut().clear();
        self.turn.set(self.turn.get().wrapping_add(1));
        let q = self.text();
        if !self.grid.get() && q.trim().chars().count() >= 2 && app().cfg().b("search.files", true) {
            let mut ask = self.ask.borrow_mut();
            let tx = ask.get_or_insert_with(|| {
                let (tx, rx) = channel();
                let to = self.hwnd.0 as isize;
                std::thread::spawn(move || find::file_worker(rx, to, FILES));
                tx
            });
            let _ = tx.send((self.turn.get(), q));
        }
        let _ = self.update();
    }

    fn rows_visible(&self) -> usize {
        4
    }

    fn render(&self) -> Result<()> {
        let a = app();
        let s = a.scale;
        let surf = self.surf.borrow();
        let Some(surf) = surf.as_ref() else { return Ok(()) };
        let hits = self.hits.borrow();
        let light = a.light();
        let grid = self.grid.get();
        let (full, bar) = (surf.w as f32, 58.0 * s);
        let w = if grid { full } else { 640.0 * s };
        let row = 44.0 * s;
        let h = if grid {
            bar + self.rows_visible() as f32 * 118.0 * s + 14.0 * s
        } else if hits.is_empty() {
            bar
        } else {
            bar + hits.len() as f32 * row + 14.0 * s
        };
        let left = (full - w) / 2.0;
        let radius = if h > bar { a.corner() * 1.25 } else { bar / 2.0 };
        self.glass.shape(left, 0.0, w, h, radius)?;
        let (mut boxes, mut pics) = (vec![], vec![]);
        surf.draw(|rt| unsafe {
            rt.SetTransform(&Matrix3x2::translation(left, 0.0));
            panel_edge(rt, w, h, radius, light)?;
            rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(0.0, 0.0, w, h), radiusX: radius, radiusY: radius }, &brush(rt, rgba(0.5, 0.5, 0.5, 0.012))?);
            let (ink, soft) = (brush(rt, a.ink(1.0))?, brush(rt, a.ink(0.5))?);
            let big = a.gfx.font(23.0 * s, 400)?;
            let sym = a.gfx.icon_font(20.0 * s)?;
            text(rt, &sym, "\u{E721}", rect(16.0 * s, 0.0, 48.0 * s, bar), &soft, Align::Center);
            let tx = 56.0 * s;
            let area = rect(tx, 0.0, w - 20.0 * s, bar);
            let q = self.text();
            if q.is_empty() {
                text(rt, &big, if grid { "Applications" } else { "Search" }, area, &brush(rt, a.ink(0.38))?, Align::Left);
            }
            text(rt, &big, &q, area, &ink, Align::Left);
            let before: String = self.typed.borrow()[..self.caret.get()].iter().collect();
            let cx = (tx + text_width(&a.gfx, &big, &before)? - if q.is_empty() { 3.0 * s } else { 0.0 }).min(w - 18.0 * s);
            rt.FillRectangle(&rect(cx, 16.0 * s, cx + 2.0 * s, bar - 16.0 * s), &brush(rt, rgba(0.04, 0.48, 1.0, 1.0))?);
            if h > bar {
                rt.FillRectangle(&rect(16.0 * s, bar - 1.0, w - 16.0 * s, bar), &brush(rt, a.ink(0.12))?);
            }
            let hot = brush(rt, a.ink(0.12))?;
            if grid {
                let f = a.gfx.font(12.0 * s, 400)?;
                let (cw, ch, ic) = ((w - 28.0 * s) / COLS as f32, 118.0 * s, 62.0 * s);
                for (n, i) in hits.iter().enumerate().skip(self.scroll.get() * COLS).take(self.rows_visible() * COLS) {
                    let k = n - self.scroll.get() * COLS;
                    let (x, y) = (14.0 * s + (k % COLS) as f32 * cw, bar + 8.0 * s + (k / COLS) as f32 * ch);
                    if n == self.sel.get() {
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(x + 3.0 * s, y, x + cw - 3.0 * s, y + ch - 4.0 * s), radiusX: 14.0 * s, radiusY: 14.0 * s }, &hot);
                    }
                    self.icons.want(&i.icon, ic as i32);
                    pics.push((&i.icon, left + x + (cw - ic) / 2.0, y + 11.0 * s, ic));
                    text(rt, &f, &shorten(&a.gfx, &f, &i.title, cw - 10.0 * s)?, rect(x + 4.0 * s, y + 80.0 * s, x + cw - 4.0 * s, y + 102.0 * s), &ink, Align::Center);
                    boxes.push((left + x, y, left + x + cw, y + ch, n));
                }
                return Ok(());
            }
            let (f, d) = (a.gfx.font(15.0 * s, 500)?, a.gfx.font(12.5 * s, 400)?);
            let ic = 28.0 * s;
            for (n, i) in hits.iter().enumerate() {
                let y = bar + 7.0 * s + n as f32 * row;
                if n == self.sel.get() {
                    rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(8.0 * s, y, w - 8.0 * s, y + row), radiusX: 11.0 * s, radiusY: 11.0 * s }, &hot);
                }
                if i.icon.is_empty() {
                    text(rt, &sym, i.glyph, rect(16.0 * s, y, 48.0 * s, y + row), &ink, Align::Center);
                } else {
                    self.icons.want(&i.icon, ic as i32);
                    pics.push((&i.icon, left + 18.0 * s, y + (row - ic) / 2.0, ic));
                }
                let detail = shorten(&a.gfx, &d, &i.detail, w * 0.42)?;
                let dw = text_width(&a.gfx, &d, &detail)?;
                text(rt, &f, &shorten(&a.gfx, &f, &i.title, w - dw - 100.0 * s)?, rect(tx + 2.0 * s, y, w - 20.0 * s, y + row), &ink, Align::Left);
                text(rt, &d, &detail, rect(tx, y, w - 22.0 * s, y + row), &soft, Align::Right);
                boxes.push((left, y, left + w, y + row, n));
            }
            Ok(())
        })?;
        *self.boxes.borrow_mut() = boxes;
        let to = surf.canvas();
        pics.iter().for_each(|p| self.icons.paint(&to, p.0, p.1, p.2, p.3));
        surf.present((a.sw - surf.w) / 2, (a.sh as f32 * 0.19) as i32, 255)
    }

    fn at(&self, l: LPARAM) -> Option<usize> {
        let (x, y) = (lo(l) as f32, hi(l) as f32);
        self.boxes.borrow().iter().find(|b| x >= b.0 && x < b.2 && y >= b.1 && y < b.3).map(|b| b.4)
    }

    fn step(&self, d: i32) {
        let n = self.hits.borrow().len() as i32;
        if n == 0 {
            return;
        }
        let i = self.sel.get() as i32 + d;
        // A list wraps around, a grid stops at its edges.
        self.sel.set(if self.grid.get() { i.clamp(0, n - 1) } else { i.rem_euclid(n) } as usize);
        let row = self.sel.get() / COLS;
        if self.grid.get() {
            self.scroll.set(self.scroll.get().clamp((row + 1).saturating_sub(self.rows_visible()), row));
        }
        let _ = self.render();
    }

    fn run(&self, n: usize) {
        let Some(act) = self.hits.borrow().get(n).map(|h| h.act.clone()) else { return };
        self.close();
        match act {
            Do::Open(w) => apps::open(&w),
            Do::Copy(t) => copy(&t),
        }
    }

    fn insert(&self, s: &str) {
        for c in s.chars().filter(|c| !c.is_control()) {
            if self.typed.borrow().len() < 200 {
                self.typed.borrow_mut().insert(self.caret.get(), c);
                self.caret.set(self.caret.get() + 1);
            }
        }
        self.typed_changed();
    }

    fn key(&self, k: VIRTUAL_KEY) -> bool {
        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
        let (n, at) = (self.typed.borrow().len(), self.caret.get());
        let grid = self.grid.get();
        match k {
            VK_ESCAPE if n > 0 => {
                self.typed.borrow_mut().clear();
                self.caret.set(0);
                self.typed_changed();
            }
            VK_ESCAPE => self.close(),
            VK_RETURN => self.run(self.sel.get()),
            VK_DOWN => self.step(if grid { COLS as i32 } else { 1 }),
            VK_UP => self.step(if grid { -(COLS as i32) } else { -1 }),
            VK_TAB => self.step(1),
            VK_LEFT if grid => self.step(-1),
            VK_RIGHT if grid => self.step(1),
            VK_LEFT | VK_RIGHT | VK_HOME | VK_END => {
                self.caret.set(match k {
                    VK_LEFT => at.saturating_sub(1),
                    VK_RIGHT => (at + 1).min(n),
                    VK_HOME => 0,
                    _ => n,
                });
                let _ = self.render();
            }
            VK_BACK if at > 0 => {
                let from = if ctrl { 0 } else { at - 1 };
                self.typed.borrow_mut().drain(from..at);
                self.caret.set(from);
                self.typed_changed();
            }
            VK_DELETE if at < n => {
                self.typed.borrow_mut().remove(at);
                self.typed_changed();
            }
            VK_V if ctrl => self.insert(&paste()),
            _ => return false,
        }
        true
    }

    pub fn describe(&self) -> String {
        let h = self.hits.borrow();
        format!("open={} grid={} typed={:?} results={}\n", self.open.get(), self.grid.get(), self.text(), h.len())
            + &h.iter().take(12).map(|h| format!("{} | {} | {:?}", h.title, h.detail, h.act)).collect::<Vec<_>>().join("\n")
    }
}

/// Cuts text that is too wide and ends it with an ellipsis.
pub fn shorten(g: &Gfx, f: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat, s: &str, w: f32) -> Result<String> {
    if text_width(g, f, s)? <= w {
        return Ok(s.into());
    }
    let c: Vec<char> = s.chars().collect();
    let (mut lo, mut hi) = (0, c.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if text_width(g, f, &(c[..mid].iter().collect::<String>() + "…"))? <= w { lo = mid } else { hi = mid - 1 }
    }
    Ok(c[..lo].iter().collect::<String>() + "…")
}

const UNICODE_TEXT: u32 = 13;

fn paste() -> String {
    unsafe {
        if OpenClipboard(None).is_err() {
            return String::new();
        }
        let mut out = String::new();
        if let Ok(h) = GetClipboardData(UNICODE_TEXT) {
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if !p.is_null() {
                let max = GlobalSize(g) / 2;
                let b = std::slice::from_raw_parts(p, max.min(400));
                out = String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())]);
                let _ = GlobalUnlock(g);
            }
        }
        let _ = CloseClipboard();
        out
    }
}

fn copy(t: &str) {
    unsafe {
        let b = wide(t);
        if OpenClipboard(Some(app().main)).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, b.len() * 2) {
            let p = GlobalLock(g) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len());
                let _ = GlobalUnlock(g);
                let _ = SetClipboardData(UNICODE_TEXT, Some(HANDLE(g.0)));
            }
        }
        let _ = CloseClipboard();
    }
}

impl Win for Search {
    fn msg(&self, _: HWND, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        match m {
            WM_ACTIVATE if w.0 & 0xffff == 0 => self.close(),
            WM_KEYDOWN => {
                if !self.key(VIRTUAL_KEY(w.0 as u16)) {
                    return None;
                }
            }
            WM_CHAR => {
                if let Some(c) = char::from_u32(w.0 as u32).filter(|c| !c.is_control()) {
                    self.insert(&c.to_string());
                }
            }
            WM_MOUSEMOVE => {
                if let Some(n) = self.at(l).filter(|n| *n != self.sel.get()) {
                    self.sel.set(n);
                    let _ = self.render();
                }
            }
            WM_LBUTTONUP => {
                if let Some(n) = self.at(l) {
                    self.run(n);
                }
            }
            WM_MOUSEWHEEL if self.grid.get() => {
                let rows = self.hits.borrow().len().div_ceil(COLS);
                let max = rows.saturating_sub(self.rows_visible());
                let up = (w.0 >> 16) as i16 > 0;
                self.scroll.set(if up { self.scroll.get().saturating_sub(1) } else { (self.scroll.get() + 1).min(max) });
                let _ = self.render();
            }
            icons::LOADED => {
                self.icons.loaded(l);
                let _ = self.render();
            }
            FILES => {
                let (turn, found) = *unsafe { Box::from_raw(l.0 as *mut Found) };
                if self.open.get() && turn == self.turn.get() {
                    *self.files.borrow_mut() = found
                        .into_iter()
                        .take(4)
                        .map(|(n, p)| Hit { title: n, detail: p.rsplit_once('\\').map_or(String::new(), |d| d.0.into()), icon: p.clone(), glyph: "", act: Do::Open(p) })
                        .collect();
                    let keep = self.sel.get();
                    let _ = self.update();
                    self.sel.set(keep.min(self.hits.borrow().len().saturating_sub(1)));
                    let _ = self.render();
                }
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

/// Reads a shortcut such as "alt+space" or "ctrl+shift+k".
pub fn hotkey(s: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let mut mods = MOD_NOREPEAT;
    let mut key = None;
    for p in s.split('+').map(|p| p.trim().to_lowercase()) {
        match p.as_str() {
            "alt" => mods |= MOD_ALT,
            "ctrl" | "control" => mods |= MOD_CONTROL,
            "shift" => mods |= MOD_SHIFT,
            "win" => mods |= MOD_WIN,
            "space" => key = Some(VK_SPACE.0 as u32),
            p if p.len() == 1 && p.as_bytes()[0].is_ascii_alphanumeric() => key = Some(p.to_uppercase().as_bytes()[0] as u32),
            p => key = Some(p.strip_prefix('f')?.parse::<u32>().ok().filter(|n| (1..=12).contains(n))? + 0x6F),
        }
    }
    key.filter(|_| mods != MOD_NOREPEAT).map(|k| (mods, k))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts() {
        assert_eq!(hotkey("alt+space"), Some((MOD_NOREPEAT | MOD_ALT, 0x20)));
        assert_eq!(hotkey("Ctrl + Shift + K"), Some((MOD_NOREPEAT | MOD_CONTROL | MOD_SHIFT, 0x4B)));
        assert_eq!(hotkey("win+f5"), Some((MOD_NOREPEAT | MOD_WIN, 0x74)));
        for bad in ["", "space", "alt", "alt+banana", "f13"] {
            assert_eq!(hotkey(bad), None, "{bad}");
        }
    }
}
