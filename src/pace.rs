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
}

pub struct Pace {
    state: Arc<State>,
    thread: Thread,
}

impl Pace {
    pub fn new(to: HWND, msg: u32) -> Self {
        let state = Arc::new(State::default());
        let (s, to) = (state.clone(), to.0 as isize);
        let run = move || {
            loop {
                while !s.on.load(SeqCst) {
                    thread::park();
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
