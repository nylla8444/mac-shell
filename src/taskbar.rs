//! Hides the Windows taskbar while the dock is running and always puts it back.
//! The earlier taskbar setting is saved to a file first, so it can be restored even after a crash.
use crate::cfg;
use std::fs;
use windows::{
    Win32::{Foundation::*, UI::{Shell::*, WindowsAndMessaging::*}},
    core::*,
};

fn note() -> std::path::PathBuf {
    cfg::dir().join("taskbar.before")
}

fn bars() -> Vec<HWND> {
    let mut v = vec![];
    unsafe {
        v.extend(FindWindowW(w!("Shell_TrayWnd"), None));
        let mut last = None;
        while let Ok(h) = FindWindowExW(None, last, w!("Shell_SecondaryTrayWnd"), None) {
            if h.is_invalid() {
                break;
            }
            v.push(h);
            last = Some(h);
        }
    }
    v
}

fn data() -> APPBARDATA {
    APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: bars().first().copied().unwrap_or_default(), ..Default::default() }
}

fn set_state(s: u32) {
    let mut d = data();
    d.lParam = LPARAM(s as isize);
    unsafe {
        SHAppBarMessage(ABM_SETSTATE, &mut d);
    }
}

pub fn hide() {
    if !note().exists() {
        let now = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data()) } as u32;
        if fs::create_dir_all(cfg::dir()).and_then(|_| fs::write(note(), now.to_string())).is_err() {
            return; // without a saved state we could not restore it, so leave the taskbar alone
        }
    }
    set_state(ABS_AUTOHIDE); // frees the space it was using
    keep_hidden();
}

/// Windows shows the taskbar again now and then, for example with the Start menu.
pub fn keep_hidden() {
    for h in bars() {
        unsafe {
            if IsWindowVisible(h).as_bool() {
                let _ = ShowWindow(h, SW_HIDE);
            }
        }
    }
}

pub fn restore() {
    let Ok(s) = fs::read_to_string(note()) else { return };
    set_state(s.trim().parse().unwrap_or(0));
    for h in bars() {
        unsafe {
            let _ = ShowWindow(h, SW_SHOWNA);
        }
    }
    let _ = fs::remove_file(note());
}

pub fn toggle() {
    if is_hidden_by_us() { restore() } else { hide() }
}

pub fn is_hidden_by_us() -> bool {
    note().exists()
}
