//! Reserves a strip at the edge of the screen, using the documented "app bar" interface.
use windows::Win32::{Foundation::*, UI::Shell::*};

pub const NOTIFY: u32 = 0x8000 + 40;

fn data(h: HWND) -> APPBARDATA {
    APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: h, uCallbackMessage: NOTIFY, ..Default::default() }
}

/// Reserves `size` pixels at the top or bottom and returns the granted rectangle.
pub fn reserve(h: HWND, top: bool, size: i32, sw: i32, sh: i32) -> RECT {
    let mut d = data(h);
    d.uEdge = if top { ABE_TOP } else { ABE_BOTTOM };
    d.rc = if top { RECT { left: 0, top: 0, right: sw, bottom: size } } else { RECT { left: 0, top: sh - size, right: sw, bottom: sh } };
    unsafe {
        SHAppBarMessage(ABM_NEW, &mut d); // harmless if already registered
        SHAppBarMessage(ABM_QUERYPOS, &mut d);
        if top { d.rc.bottom = d.rc.top + size } else { d.rc.top = d.rc.bottom - size }
        SHAppBarMessage(ABM_SETPOS, &mut d);
    }
    d.rc
}

pub fn release(h: HWND) {
    unsafe {
        SHAppBarMessage(ABM_REMOVE, &mut data(h));
    }
}
