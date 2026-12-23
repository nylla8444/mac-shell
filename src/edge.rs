//! One invisible row of pixels at the bottom of the screen. Resting the mouse there brings a hidden dock back.
use crate::{app::app, gfx::*, win::*};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use windows::{
    Win32::{
        Foundation::*,
        UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::*,
};

const WAIT: usize = 1;

pub struct Edge {
    pub hwnd: HWND,
    surf: RefCell<Option<Surface>>,
    over: Cell<bool>,
}

impl Edge {
    pub fn new() -> Result<Rc<Self>> {
        let hwnd = create(w!("mac-shell edge"), false)?;
        let e = Rc::new(Self { hwnd, surf: Default::default(), over: Default::default() });
        attach(hwnd, e.clone());
        Ok(e)
    }

    pub fn show(&self, on: bool) -> Result<()> {
        let a = app();
        if on && self.surf.borrow().is_none() {
            let s = Surface::new(&a.gfx, self.hwnd, a.sw, 1)?;
            s.canvas().fill(0, 0, a.sw, 1, 0x0100_0000); // Windows only sends the mouse to pixels that are not fully clear
            s.present(0, a.sh - 1, 255)?;
            *self.surf.borrow_mut() = Some(s);
        }
        unsafe {
            let _ = ShowWindow(self.hwnd, if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
        Ok(())
    }

    fn tell(&self, on: bool) {
        if let Some(d) = app().dock.get() {
            d.edge(on);
        }
    }
}

impl Win for Edge {
    fn msg(&self, h: HWND, m: u32, w: WPARAM, _: LPARAM) -> Option<LRESULT> {
        unsafe {
            match m {
                WM_MOUSEMOVE => {
                    if !self.over.replace(true) {
                        let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 });
                        SetTimer(Some(h), WAIT, app().cfg().n("dock.autohide_delay", 100.0, 0.0, 3000.0) as u32, None);
                    }
                }
                WM_MOUSELEAVE => {
                    self.over.set(false);
                    let _ = KillTimer(Some(h), WAIT);
                    self.tell(false);
                }
                WM_TIMER if w.0 == WAIT => {
                    let _ = KillTimer(Some(h), WAIT);
                    self.tell(self.over.get());
                }
                _ => return None,
            }
        }
        Some(LRESULT(0))
    }
}
