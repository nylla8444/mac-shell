//! Pop-up glass menus.
use crate::{app::app, gfx::*, glass::Glass, win::*};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Direct2D::*,
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::*,
};

pub type Action = Rc<dyn Fn()>;

#[derive(Clone, Default)]
pub struct Item {
    pub label: String,
    pub detail: String,
    pub on: bool,
    pub action: Option<Action>, // an item without an action is shown as plain information
}

impl Item {
    pub fn new(label: &str, f: impl Fn() + 'static) -> Self {
        Self { label: label.into(), action: Some(Rc::new(f)), ..Default::default() }
    }
    pub fn info(label: &str, detail: &str) -> Self {
        Self { label: label.into(), detail: detail.into(), ..Default::default() }
    }
    pub fn line() -> Self {
        Self::default()
    }
    pub fn detail(mut self, d: &str) -> Self {
        self.detail = d.into();
        self
    }
    pub fn check(mut self, on: bool) -> Self {
        self.on = on;
        self
    }
    fn is_line(&self) -> bool {
        self.label.is_empty()
    }
}

/// Where the menu grows from.
#[derive(Clone, Copy)]
pub enum At {
    Below(i32, i32),
    Above(i32, i32), // centred on x, bottom edge at y
}

pub struct Menu {
    pub hwnd: HWND,
    glass: Glass,
    surf: RefCell<Option<Surface>>,
    items: RefCell<Vec<Item>>,
    hover: Cell<Option<usize>>,
    pos: Cell<(i32, i32)>,
    pub open: Cell<bool>,
    closed_at: Cell<u64>,
}

const ROW: f32 = 25.0;
const LINE: f32 = 11.0;
const PAD: f32 = 6.0;

impl Menu {
    pub fn new(c: &crate::glass::Compose) -> Result<Rc<Self>> {
        let m = Rc::new(Self {
            hwnd: create(w!("mac-shell menu"), true)?,
            glass: Glass::new(c)?,
            surf: RefCell::new(None),
            items: Default::default(),
            hover: Cell::new(None),
            pos: Cell::new((0, 0)),
            open: Cell::new(false),
            closed_at: Cell::new(0),
        });
        attach(m.hwnd, m.clone());
        Ok(m)
    }

    /// True just after closing, so clicking the same button again closes the menu instead of reopening it.
    pub fn just_closed(&self) -> bool {
        unsafe { windows::Win32::System::SystemInformation::GetTickCount64() - self.closed_at.get() < 200 }
    }

    pub fn show(&self, at: At, items: Vec<Item>) -> Result<()> {
        let a = app();
        let s = a.scale;
        let f = a.gfx.font(13.0 * s, 400)?;
        let mut w: f32 = 170.0 * s;
        let mut h = 2.0 * PAD * s;
        for i in &items {
            let tw = text_width(&a.gfx, &f, &i.label)? + if i.detail.is_empty() { 0.0 } else { text_width(&a.gfx, &f, &i.detail)? + 28.0 * s };
            w = w.max(tw + 48.0 * s);
            h += if i.is_line() { LINE } else { ROW } * s;
        }
        let (w, h) = (w.ceil() as i32, h.ceil() as i32);
        let m = (6.0 * s) as i32;
        let (x, y) = match at {
            At::Below(x, y) => (x, y),
            At::Above(x, y) => (x - w / 2, y - h),
        };
        let (x, y) = (x.min(a.sw - w - m).max(m), y.min(a.sh - h - m).max(0));
        *self.items.borrow_mut() = items;
        self.hover.set(None);
        self.pos.set((x, y));
        *self.surf.borrow_mut() = Some(Surface::new(&a.gfx, self.hwnd, w, h)?);
        a.tint(&self.glass)?;
        self.glass.place(x, y, w, h, a.corner() * 0.6)?;
        self.render()?;
        self.open.set(true);
        self.glass.show(true);
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetWindowPos(self.glass.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            let _ = SetForegroundWindow(self.hwnd);
        }
        Ok(())
    }

    pub fn close(&self) {
        if self.open.replace(false) {
            self.closed_at.set(unsafe { windows::Win32::System::SystemInformation::GetTickCount64() });
            self.glass.show(false);
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            *self.surf.borrow_mut() = None; // free the pixels while the menu is closed
        }
    }

    fn render(&self) -> Result<()> {
        let a = app();
        let s = a.scale;
        let surf = self.surf.borrow();
        let Some(surf) = surf.as_ref() else { return Ok(()) };
        let light = a.light();
        surf.draw(|rt| {
            panel_edge(rt, surf.w as f32, surf.h as f32, a.corner() * 0.6, light)?;
            let ink = brush(rt, a.ink(1.0))?;
            let soft = brush(rt, a.ink(0.5))?;
            let white = brush(rt, rgba(1.0, 1.0, 1.0, 1.0))?;
            let accent = brush(rt, rgba(0.04, 0.48, 1.0, 1.0))?;
            let f = a.gfx.font(13.0 * s, 400)?;
            let tick = a.gfx.icon_font(10.0 * s)?;
            let mut y = PAD * s;
            for (n, i) in self.items.borrow().iter().enumerate() {
                let w = surf.w as f32;
                if i.is_line() {
                    let line = brush(rt, a.ink(0.14))?;
                    let ly = (y + LINE * s / 2.0).round();
                    unsafe { rt.FillRectangle(&rect(14.0 * s, ly, w - 14.0 * s, ly + 1.0), &line) };
                    y += LINE * s;
                    continue;
                }
                let hot = self.hover.get() == Some(n) && i.action.is_some();
                if hot {
                    unsafe {
                        rt.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT { rect: rect(5.0 * s, y, w - 5.0 * s, y + ROW * s), radiusX: 7.0 * s, radiusY: 7.0 * s },
                            &accent,
                        )
                    };
                }
                let main = if hot { &white } else if i.action.is_some() { &ink } else { &soft };
                let row = |l: f32, r: f32| rect(l, y, r, y + ROW * s);
                if i.on {
                    text(rt, &tick, "\u{E73E}", row(9.0 * s, 24.0 * s), main, Align::Left);
                }
                text(rt, &f, &i.label, row(24.0 * s, w - 14.0 * s), main, Align::Left);
                text(rt, &f, &i.detail, row(24.0 * s, w - 14.0 * s), if hot { &white } else { &soft }, Align::Right);
                y += ROW * s;
            }
            Ok(())
        })?;
        let (x, y) = self.pos.get();
        surf.present(x, y, 255)
    }

    fn at(&self, my: i32) -> Option<usize> {
        let s = app().scale;
        let mut y = PAD * s;
        for (n, i) in self.items.borrow().iter().enumerate() {
            let h = if i.is_line() { LINE } else { ROW } * s;
            if (my as f32) >= y && (my as f32) < y + h {
                return i.action.is_some().then_some(n);
            }
            y += h;
        }
        None
    }

    fn step(&self, d: i32) {
        let items = self.items.borrow();
        let n = items.len() as i32;
        let mut i = self.hover.get().map_or(if d > 0 { -1 } else { n }, |h| h as i32);
        for _ in 0..n {
            i = (i + d).rem_euclid(n);
            if items[i as usize].action.is_some() {
                self.hover.set(Some(i as usize));
                break;
            }
        }
        drop(items);
        let _ = self.render();
    }

    fn run(&self, n: Option<usize>) {
        let act = n.and_then(|n| self.items.borrow().get(n).and_then(|i| i.action.clone()));
        if let Some(f) = act {
            self.close();
            f();
        }
    }

    pub fn labels(&self) -> Vec<String> {
        self.items.borrow().iter().map(|i| i.label.clone()).collect()
    }
}

impl Win for Menu {
    fn msg(&self, _: HWND, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        match m {
            WM_ACTIVATE if w.0 & 0xffff == 0 => self.close(),
            WM_MOUSEMOVE => {
                let n = self.at(hi(l));
                if self.hover.replace(n) != n {
                    let _ = self.render();
                }
            }
            WM_LBUTTONUP | WM_RBUTTONUP => self.run(self.at(hi(l))),
            WM_KEYDOWN => match VIRTUAL_KEY(w.0 as u16) {
                VK_ESCAPE => self.close(),
                VK_DOWN => self.step(1),
                VK_UP => self.step(-1),
                VK_RETURN => self.run(self.hover.get()),
                _ => return None,
            },
            _ => return None,
        }
        Some(LRESULT(0))
    }
}
