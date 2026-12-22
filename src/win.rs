//! One window procedure for every window; each window is an object that handles its own messages.
use crate::gfx::register;
use std::rc::Rc;
use windows::{
    Win32::{Foundation::*, UI::WindowsAndMessaging::*},
    core::*,
};

pub trait Win {
    fn msg(&self, h: HWND, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT>;
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Rc<dyn Win>;
        if !p.is_null() {
            // Keep the object alive while it handles the message.
            let o = (*p).clone();
            if let Some(r) = o.msg(h, m, w, l) {
                return r;
            }
        }
        DefWindowProcW(h, m, w, l)
    }
}

pub fn create(title: PCWSTR, activate: bool) -> Result<HWND> {
    unsafe {
        let class = w!("MacShellWindow");
        let hi = register(class, Some(proc))?;
        let mut ex = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
        if !activate {
            ex |= WS_EX_NOACTIVATE;
        }
        CreateWindowExW(ex, class, title, WS_POPUP, 0, 0, 0, 0, None, None, Some(hi), None)
    }
}

pub fn attach(h: HWND, o: Rc<dyn Win>) {
    unsafe {
        SetWindowLongPtrW(h, GWLP_USERDATA, Box::into_raw(Box::new(o)) as isize);
    }
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub fn lo(l: LPARAM) -> i32 {
    (l.0 & 0xffff) as i16 as i32
}
pub fn hi(l: LPARAM) -> i32 {
    ((l.0 >> 16) & 0xffff) as i16 as i32
}
