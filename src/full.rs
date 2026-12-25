//! Is a full-screen app in front? Windows tells the menu bar, but it also counts a frame that covers the screen and lets
//! the mouse through, like the one Snipping Tool lays over everything while it records. Such a frame hides nothing.
use crate::app::app;
use std::cell::Cell;
use windows::{
    Win32::{Foundation::*, Graphics::Dwm::*, UI::WindowsAndMessaging::*},
    core::*,
};

thread_local! {
    static SAID: Cell<bool> = const { Cell::new(false) }; // what Windows last told us
    static IS: Cell<bool> = const { Cell::new(false) };   // what the bar and the dock were told
}

/// One visible window, seen from the front.
#[derive(Clone, Copy, Default)]
struct Seen {
    fills: bool,   // covers the whole screen
    through: bool, // the mouse goes through it
    above: bool,   // always on top, like a small toolbar
}

/// Windows says there is a full-screen app. False when that is only a frame with ordinary windows behind it.
fn real(front_to_back: &[Seen]) -> bool {
    let mut frame = false;
    for w in front_to_back {
        match w {
            Seen { through: true, fills, .. } => frame |= fills,
            Seen { fills: true, .. } => return true,
            Seen { above: true, .. } => {}
            _ => break, // an ordinary window or the desktop
        }
    }
    !frame
}

fn look(h: HWND) -> Option<Seen> {
    unsafe {
        let (mut hidden, mut r) = (0u32, RECT::default());
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut hidden as *mut _ as *mut _, 4);
        if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || hidden != 0 || GetWindowRect(h, &mut r).is_err() || r.right <= r.left || r.bottom <= r.top {
            return None;
        }
        let ex = WINDOW_EX_STYLE(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32);
        let fills = r.left <= 0 && r.top <= 0 && r.right >= app().sw && r.bottom >= app().sh && !desktop(h);
        if !fills && GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid()) {
            return None; // a dialog or tooltip says nothing about the window it belongs to
        }
        Some(Seen { fills, through: ex.contains(WS_EX_TRANSPARENT | WS_EX_LAYERED), above: ex.contains(WS_EX_TOPMOST) })
    }
}

fn desktop(h: HWND) -> bool {
    let mut b = [0u16; 16];
    let n = unsafe { GetClassNameW(h, &mut b) } as usize;
    matches!(String::from_utf16_lossy(&b[..n]).as_str(), "Progman" | "WorkerW")
}

fn windows() -> Vec<Seen> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        if let Some(s) = look(h) {
            unsafe { (*(l.0 as *mut Vec<Seen>)).push(s) };
        }
        true.into()
    }
    let mut v: Vec<Seen> = vec![];
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut v as *mut _ as isize)) };
    v
}

/// Windows says that a full-screen app came or went.
pub fn said(on: bool) {
    SAID.set(on);
    check();
}

/// Looks again, because Windows stays silent when a video goes full screen while the frame is there.
pub fn check() {
    let on = SAID.get() && real(&windows());
    if IS.replace(on) != on {
        crate::fullscreen(on);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: Seen = Seen { fills: false, through: false, above: false };
    const GAME: Seen = Seen { fills: true, ..APP };
    const FRAME: Seen = Seen { fills: true, through: true, above: true };
    const TOOLBAR: Seen = Seen { above: true, ..APP };

    #[test]
    fn a_recording_frame_is_not_a_full_screen_app() {
        assert!(!real(&[TOOLBAR, FRAME, APP]), "recording the desktop");
        assert!(!real(&[TOOLBAR, FRAME, APP, GAME]), "the full-screen app is behind another window");
        assert!(!real(&[TOOLBAR, FRAME]), "nothing open at all");
        assert!(real(&[TOOLBAR, FRAME, GAME, APP]), "recording a game");
        assert!(real(&[FRAME, TOOLBAR, Seen { above: true, ..GAME }]), "recording a game that is always on top");
    }

    #[test]
    fn without_a_frame_windows_is_right() {
        assert!(real(&[GAME, APP]));
        assert!(real(&[APP, APP]), "a game that Windows knows and we do not");
        assert!(real(&[Seen { through: true, ..TOOLBAR }, APP]), "a small overlay is no frame");
    }
}
