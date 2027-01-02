//! Ticks once per screen refresh while something moves. The helper thread sleeps the rest of the time.
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    thread::{self, Thread},
    time::{Duration, Instant},
};
use windows::Win32::{Foundation::*, Graphics::Dwm::DwmFlush, UI::WindowsAndMessaging::PostMessageW};

#[derive(Default)]
struct State {
    on: AtomicBool,
    queued: AtomicBool, // a tick is waiting or being handled, so never send a second one
    end: AtomicBool,
}

pub struct Pace {
    state: Arc<State>,
    thread: Thread,
}

impl Drop for Pace {
    fn drop(&mut self) {
        self.state.end.store(true, SeqCst);
        self.thread.unpark();
    }
}

impl Pace {
    pub fn new(to: HWND, msg: u32) -> Self {
        Self::calm(to, msg, Duration::ZERO)
    }

    /// Lets refreshes go by for at least this long after each tick, for small things that need no more pictures.
    pub fn calm(to: HWND, msg: u32, rest: Duration) -> Self {
        let state = Arc::new(State::default());
        let (s, to) = (state.clone(), to.0 as isize);
        let run = move || {
            while !s.end.load(SeqCst) {
                if !s.on.load(SeqCst) {
                    thread::park();
                    continue;
                }
                if !rest.is_zero() {
                    thread::sleep(rest);
                    if !s.on.load(SeqCst) {
                        continue; // stopped meanwhile
                    }
                }
                let t = Instant::now();
                let ok = unsafe { DwmFlush() }.is_ok(); // returns when Windows has just shown a picture
                if !ok || t.elapsed() < Duration::from_micros(500) {
                    thread::sleep(Duration::from_millis(4)); // screen off or similar: do not spin
                }
                if !s.queued.swap(true, SeqCst) && unsafe { PostMessageW(Some(HWND(to as *mut _)), msg, WPARAM(0), LPARAM(0)) }.is_err() {
                    s.queued.store(false, SeqCst);
                }
            }
        };
        let thread = thread::Builder::new().stack_size(64 * 1024).spawn(run).expect("a small thread").thread().clone();
        Self { state, thread }
    }

    /// Starts or stops the ticks. Returns whether they were running.
    pub fn set(&self, on: bool) -> bool {
        let was = self.state.on.swap(on, SeqCst);
        if on && !was {
            self.thread.unpark();
        }
        was
    }

    pub fn on(&self) -> bool {
        self.state.on.load(SeqCst)
    }

    /// Call when a tick has been handled. Mouse input gets its turn before the next one.
    pub fn done(&self) {
        self.state.queued.store(false, SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::{
        Win32::UI::WindowsAndMessaging::*,
        core::w,
    };

    const TICK: u32 = WM_APP + 1;

    /// A window that is never shown counts the ticks that reach it.
    #[test]
    fn ticks_stop_when_nothing_plays() {
        let h = unsafe { CreateWindowExW(Default::default(), w!("STATIC"), None, WS_POPUP, 0, 0, 0, 0, None, None, None, None) }.unwrap();
        let p = Pace::calm(h, TICK, Duration::from_millis(10));
        let ticks = |ms| {
            let (t, mut n, mut m) = (Instant::now(), 0, MSG::default());
            while t.elapsed() < Duration::from_millis(ms) {
                while unsafe { PeekMessageW(&mut m, Some(h), TICK, TICK, PM_REMOVE) }.as_bool() {
                    n += 1;
                    p.done();
                }
                thread::sleep(Duration::from_millis(1));
            }
            n
        };
        assert_eq!(ticks(100), 0); // not before something plays
        for _ in 0..2 {
            p.set(true);
            let n = ticks(300);
            assert!((3..=30).contains(&n), "{n}"); // and it rests in between
            p.set(false);
            ticks(100); // one may still be on its way
            assert_eq!(ticks(200), 0);
        }
        unsafe { DestroyWindow(h) }.unwrap();
    }
}
