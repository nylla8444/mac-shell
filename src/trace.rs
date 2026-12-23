//! Dock frame timing for tools/test-smooth.ps1. Does nothing unless MAC_SHELL_TRACE is set.
use std::{cell::RefCell, sync::OnceLock, time::Instant};

thread_local!(static LOG: RefCell<Vec<(&'static str, f64, f64, f32)>> = const { RefCell::new(vec![]) });

fn start() -> Option<Instant> {
    static S: OnceLock<Option<Instant>> = OnceLock::new();
    *S.get_or_init(|| std::env::var_os("MAC_SHELL_TRACE").map(|_| Instant::now()))
}

/// Notes a piece of work: when it began, how long it took and where the mouse was.
pub fn note(what: &'static str, began: Instant, x: f32) {
    if let Some(s) = start() {
        let row = (what, (began - s).as_secs_f64() * 1000.0, began.elapsed().as_secs_f64() * 1000.0, x);
        LOG.with_borrow_mut(|l| if l.len() < 100_000 { l.push(row) });
    }
}

pub fn save() {
    if start().is_some() {
        let t: String = LOG.with_borrow(|l| l.iter().map(|r| format!("{},{:.3},{:.3},{:.1}\n", r.0, r.1, r.2, r.3)).collect());
        let _ = std::fs::write(crate::cfg::dir().join("frames.csv"), format!("what,at_ms,took_ms,mouse\n{t}"));
    }
}

pub fn init() {
    start();
}

/// Times everything until it goes out of scope.
pub struct Span(&'static str, Instant);

impl Span {
    pub fn new(what: &'static str) -> Self {
        Self(what, Instant::now())
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        note(self.0, self.1, 0.0);
    }
}
