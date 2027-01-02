//! The island: a small black pill in the middle of the menu bar that grows to show what is happening,
//! such as the song that is playing, a timer, the volume while it changes, or the charger. A click opens it: for the
//! player, for the timer that runs, or for quick timers and the battery. Everything is drawn here, by us.
use crate::{
    app::app,
    apps,
    cfg, gfx::*,
    media::{self, COVER, Press, Song},
    menu::{At, Item},
    pace::Pace,
    settings,
    signs::{Sign, draw_battery, sign},
    sys,
    win::*,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        },
        Media::Audio::{AUDIO_VOLUME_NOTIFICATION_DATA, Endpoints::*, PlaySoundW, SND_ALIAS, SND_ASYNC, SND_FLAGS, SND_LOOP, SND_NODEFAULT},
        UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::*,
};
use windows_numerics::{Matrix3x2, Vector2};

const STEP: u32 = WM_APP + 20;
const BEAT: u32 = WM_APP + 30; // the bars that move while music plays
const END: usize = 2; // look again: something was only shown for a moment
const LEAVE: usize = 3; // the mouse went away
const ASK: usize = 4; // several messages about one new song come at once
const SECOND: usize = 5; // the timer shows another second, or is over

const RINGS: u64 = 30; // seconds that the end of a timer is heard, and 10 in a full screen, where nobody can stop it
const STAYS: u64 = 600; // seconds that it is seen
const ORANGE: [f32; 3] = [1.0, 0.62, 0.04];

/// The largest size, with a little room for the bounce.
const W: f32 = 390.0;
const H: f32 = 214.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Show {
    /// Nothing at all, for those who do not want to see the empty pill.
    Gone,
    Idle,
    Music,
    /// A new song, with its name.
    Track,
    Volume,
    Power,
    /// The player, after a click. With the timer below it, when one runs.
    Player,
    /// A timer runs.
    Timing,
    /// The same after a click, with buttons.
    Clock,
    /// Quick timers and the battery, after a click on the empty pill.
    Panel,
    /// The timer is over.
    Ring,
}
use Show::*;

/// The buttons.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Song(Press),
    /// A new timer of this many seconds.
    Start(u32),
    /// Stops the timer for a while, or lets it go on.
    Hold,
    Cancel,
    Again,
    Silence,
}

/// A timer. Times are milliseconds of the PC's clock, so sleep counts too.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Countdown {
    total: u32, // seconds
    end: u64,   // 0 while it stands still
    left: u64,  // what is left then
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

impl Countdown {
    fn new(total: u32, now: u64) -> Self {
        Self { total, end: now + total as u64 * 1000, left: 0 }
    }
    fn left(&self, now: u64) -> u64 {
        // never more than all of it, also when somebody changed the PC's clock
        if self.end == 0 { self.left } else { self.end.saturating_sub(now) }.min(self.total as u64 * 1000)
    }
    fn hold(self, now: u64) -> Self {
        let left = self.left(now);
        if self.end == 0 { Self { end: now + left, left: 0, ..self } } else { Self { end: 0, left, ..self } }
    }
    /// Milliseconds until it shows another number.
    fn next(&self, now: u64) -> u64 {
        self.left(now).saturating_sub(1) % 1000 + 1
    }
    fn write(&self) -> String {
        format!("{} {} {}", self.total, self.end, self.left)
    }
    fn read(s: &str) -> Option<Self> {
        let v: Vec<u64> = s.split_whitespace().map_while(|p| p.parse().ok()).collect();
        (v.len() == 3 && (1..=86400).contains(&v[0]) && (v[1] > 0 || v[2] > 0)).then(|| Self { total: v[0] as u32, end: v[1], left: v[2] })
    }
}

/// The time that is left, as a clock shows it: a second counts until it is over.
fn whole(ms: u64) -> f64 {
    ms.div_ceil(1000) as f64
}

/// A length of time in words, short enough for a button.
fn words(s: u32) -> String {
    match (s / 3600, s / 60 % 60, s % 60) {
        (0, 0, s) => format!("{s} sec"),
        (0, m, 0) => format!("{m} min"),
        (h, 0, 0) => format!("{h} h"),
        (h, m, 0) => format!("{h} h {m}"),
        _ => clock(s as f64),
    }
}

/// The quick timers of the settings, in seconds.
fn quick() -> Vec<u32> {
    minutes(&app().cfg().s("island.timers", "5 10 25"))
}

fn minutes(s: &str) -> Vec<u32> {
    s.split(|c: char| !c.is_ascii_digit()).filter_map(|p| p.parse().ok()).filter(|m| (1..=1440).contains(m)).take(4).map(|m: u32| m * 60).collect()
}

fn battery_words(b: sys::Battery) -> (&'static str, [f32; 3]) {
    match b {
        _ if b.plugged && b.pct >= 99 => ("Charged", [0.20, 0.84, 0.35]),
        _ if b.charging => ("Charging", [0.20, 0.84, 0.35]),
        _ if b.plugged => ("Plugged In", [0.20, 0.84, 0.35]),
        _ if b.pct <= 20 => ("Low Battery", [1.0, 0.27, 0.23]),
        _ => ("On Battery", [1.0, 1.0, 1.0]),
    }
}

/// Windows' own alarm sound, again and again. Without `on` it stops.
fn alarm(on: bool) -> bool {
    unsafe {
        if on { PlaySoundW(w!("Notification.Looping.Alarm"), None, SND_ALIAS | SND_ASYNC | SND_LOOP | SND_NODEFAULT).as_bool() } else { PlaySoundW(None, None, SND_FLAGS(0)).as_bool() }
    }
}

/// A value on a spring.
#[derive(Clone, Copy, Default)]
struct Spring {
    x: f32,
    v: f32,
}

impl Spring {
    fn step(&mut self, to: f32, ms: f32) {
        let mut t = ms / 1000.0;
        while t > 0.0 {
            let dt = t.min(0.004);
            self.v += (430.0 * (to - self.x) - 31.0 * self.v) * dt;
            self.x += self.v * dt;
            t -= dt;
        }
    }
    fn rests(&self, to: f32) -> bool {
        (self.x - to).abs() < 0.15 && self.v.abs() < 3.0
    }
}

/// Windows calls this from a thread of its own whenever the volume changes.
#[implement(IAudioEndpointVolumeCallback)]
struct Ear(isize);

impl IAudioEndpointVolumeCallback_Impl for Ear_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        unsafe { PostMessageW(Some(HWND(self.0 as *mut _)), crate::SOUND, WPARAM(0), LPARAM(0)) }
    }
}

struct Heard {
    device: String,
    volume: IAudioEndpointVolume,
    ear: IAudioEndpointVolumeCallback,
}

impl Drop for Heard {
    fn drop(&mut self) {
        let _ = unsafe { self.volume.UnregisterControlChangeNotify(&self.ear) };
    }
}

pub struct Island {
    pub hwnd: HWND,
    surf: RefCell<Option<Surface>>,
    pace: Pace,
    last: Cell<Instant>,
    size: Cell<(Spring, Spring)>,
    level: Cell<Spring>, // the volume bar
    now: Cell<Show>,
    was: Cell<Show>,
    since: Cell<Instant>,
    brief: Cell<Option<(Show, Instant)>>, // until then
    open: Cell<bool>,
    hover: Cell<bool>,
    real: Cell<bool>, // the real mouse did this, not a test
    covered: Cell<bool>,
    song: RefCell<Option<Song>>,
    named: RefCell<(String, String)>, // the last song whose name was shown
    read: Cell<Instant>,
    stopped: Cell<Instant>, // when the music was paused
    tint: Cell<[f32; 3]>,
    volume: Cell<Option<(u32, bool)>>,
    battery: Cell<sys::Battery>,
    heard: RefCell<Option<Heard>>,
    down: Cell<Option<Hit>>,
    timer: Cell<Option<Countdown>>,
    ring: Cell<Option<(u32, Instant)>>, // how long the timer was, and when it ended
    loud: Cell<bool>,
    beats: Pace,
    told: Cell<u64>, // the second that the player shows, counted from the start
    started: Instant,
}

/// Makes the island, or puts it away, as the settings say.
pub fn layout() {
    let (a, c) = (app(), app().cfg());
    let on = c.b("island.enabled", true) && a.bar.get().is_some();
    if on && a.island.get().is_none() {
        if let Ok(i) = Island::new() {
            let _ = a.island.set(i);
        }
    }
    if let Some(i) = a.island.get() {
        i.arrange(on);
    }
}

fn after(ms: u64) -> Instant {
    Instant::now() + Duration::from_millis(ms)
}

fn clock(s: f64) -> String {
    let s = s.max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// The colour of a cover that stands out most, made bright enough for black. White for one without colour.
fn strongest(px: &[u8]) -> [f32; 3] {
    let (mut sum, mut all) = ([0.0f32; 3], 0.0f32);
    for p in px.chunks_exact(4).step_by(7) {
        let c = [p[2], p[1], p[0]].map(|v| v as f32 / 255.0);
        let (hi, lo) = (c.iter().fold(0.0f32, |a, b| a.max(*b)), c.iter().fold(1.0f32, |a, b| a.min(*b)));
        let w = (hi - lo).powi(2) * hi;
        all += w;
        for i in 0..3 {
            sum[i] += c[i] * w;
        }
    }
    let n = px.len() as f32 / 28.0;
    if n < 1.0 || all / n < 0.004 {
        return [0.92; 3];
    }
    let c = sum.map(|v| v / all);
    let hi = c.iter().fold(0.0f32, |a, b| a.max(*b)).max(0.01);
    c.map(|v| 0.18 + 0.82 * v / hi)
}

/// Whether the bars are drawn again and again: only while something plays and they can be seen.
fn moves(playing: bool, bars: bool, covered: bool) -> bool {
    playing && bars && !covered
}

/// How high the bars stand at a moment, 0 to 1. Each has a rhythm of its own.
fn bars(t: f32) -> [f32; 4] {
    [(7.3, 0.0), (9.7, 1.3), (8.1, 2.9), (11.3, 4.1)].map(|(f, p)| {
        let v = (t * f + p).sin() * 0.6 + (t * f * 0.37 + p * 2.0).sin() * 0.4;
        0.22 + 0.78 * (v * 0.5 + 0.5)
    })
}

impl Island {
    fn new() -> Result<Rc<Self>> {
        // On the bar, or every click there would put the bar in front, and it would take the clicks meant for the pill.
        let hwnd = create_on(w!("lumra island"), false, app().bar.get().map(|b| b.hwnd))?;
        let now = Instant::now();
        let o = Rc::new(Self {
            hwnd,
            surf: Default::default(),
            pace: Pace::new(hwnd, STEP),
            last: Cell::new(now),
            size: Default::default(),
            level: Default::default(),
            now: Cell::new(Gone),
            was: Cell::new(Gone),
            since: Cell::new(now),
            brief: Default::default(),
            open: Default::default(),
            hover: Default::default(),
            real: Default::default(),
            covered: Default::default(),
            song: Default::default(),
            named: Default::default(),
            read: Cell::new(now),
            stopped: Cell::new(now),
            tint: Cell::new([0.92; 3]),
            volume: Cell::new(sys::volume()),
            battery: Cell::new(sys::battery()),
            heard: Default::default(),
            down: Default::default(),
            timer: Default::default(),
            ring: Default::default(),
            loud: Default::default(),
            beats: Pace::calm(hwnd, BEAT, Duration::from_millis(45)), // some 20 a second, as every picture costs Windows too. An end of a bar in the pill moves about a pixel each time
            told: Default::default(),
            started: now,
        });
        // A timer goes on when Lumra is started again. One that ended some minutes ago is still told about.
        let t = std::fs::read_to_string(cfg::dir().join("timer.txt")).ok().and_then(|s| Countdown::read(&s));
        o.timer.set(t);
        if t.is_some_and(|t| t.end != 0 && t.end + STAYS * 1000 < self::now()) {
            o.set(None);
        }
        attach(hwnd, o.clone());
        Ok(o)
    }

    fn arrange(&self, on: bool) {
        let a = app();
        if !on {
            self.open.set(false);
            self.brief.set(None);
            self.quiet();
            self.set(None);
            *self.song.borrow_mut() = None;
            *self.heard.borrow_mut() = None;
            *self.surf.borrow_mut() = None;
            self.pace.set(false);
            self.beats.set(false);
            self.now.set(Gone);
            self.size.set(Default::default());
            for t in [END, LEAVE, ASK, SECOND] {
                let _ = unsafe { KillTimer(Some(self.hwnd), t) };
            }
            let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
            return;
        }
        let first = self.surf.borrow().is_none();
        *self.surf.borrow_mut() = Surface::new(&a.gfx, self.hwnd, (W * a.scale) as i32, (H * a.scale) as i32).ok();
        self.listen();
        if first && !self.covered.get() {
            let _ = unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
        }
        self.look_up(None);
        self.update();
        let _ = self.render();
    }

    fn on(&self) -> bool {
        self.surf.borrow().is_some()
    }

    /// Hears about volume changes of the loudspeaker in use. Looks whether that is still the same one.
    fn listen(&self) {
        let Ok((device, volume)) = sys::speaker() else {
            *self.heard.borrow_mut() = None;
            return;
        };
        if self.heard.borrow().as_ref().is_some_and(|h| h.device == device) {
            return;
        }
        self.volume.set(sys::volume()); // headphones have a volume of their own, that is no change
        let ear: IAudioEndpointVolumeCallback = Ear(app().main.0 as isize).into();
        let ok = unsafe { volume.RegisterControlChangeNotify(&ear) }.is_ok();
        *self.heard.borrow_mut() = ok.then_some(Heard { device, volume, ear });
    }

    fn look_up(&self, press: Option<Press>) {
        let c = app().cfg();
        if self.on() && c.b("island.music", true) {
            media::ask(app().main, c.s("island.player", "").to_lowercase(), press);
        } else if self.song.borrow().is_some() {
            *self.song.borrow_mut() = None;
            self.open.set(false);
        }
    }

    fn set(&self, t: Option<Countdown>) {
        if self.timer.replace(t) != t {
            let f = cfg::dir().join("timer.txt");
            let _ = match t {
                Some(t) => std::fs::write(f, t.write()),
                None => std::fs::remove_file(f),
            };
        }
    }

    /// Starts a timer, in place of the one that runs.
    pub fn start(&self, seconds: u32) {
        if self.on() {
            self.quiet();
            self.set(Some(Countdown::new(seconds.clamp(1, 86400), now())));
            self.update();
            self.redraw();
        }
    }

    pub fn cancel(&self) {
        self.quiet();
        self.set(None);
        self.open.set(false);
        self.update();
        self.redraw();
    }

    fn hold(&self) {
        self.set(self.timer.get().map(|t| t.hold(now())));
        self.update();
        self.redraw();
    }

    /// The end of a timer was noticed.
    fn quiet(&self) {
        self.ring.set(None);
        if self.loud.replace(false) {
            alarm(false);
        }
    }

    /// Another second of the timer, or of its ringing.
    fn second(&self) {
        if let Some((_, since)) = self.ring.get() {
            let s = since.elapsed().as_secs();
            if s >= if self.covered.get() { 10 } else { RINGS } && self.loud.replace(false) {
                alarm(false);
            }
            if s >= STAYS {
                self.quiet();
                self.update();
            } else if s < RINGS && !self.covered.get() {
                let (mut w, mut h) = self.size.get();
                (w.v, h.v) = (w.v + 150.0, h.v + 40.0);
                self.size.set((w, h));
                self.animate();
            }
        } else if let Some(t) = self.timer.get().filter(|t| t.left(now()) == 0) {
            self.set(None);
            self.open.set(false);
            self.ring.set(Some((t.total, Instant::now())));
            self.loud.set(app().cfg().b("island.sound", true) && alarm(true));
            self.update();
        } else if self.counts() {
            self.redraw();
        }
        self.wind();
    }

    /// True while a timer is in the picture.
    fn counts(&self) -> bool {
        !self.covered.get() && matches!(self.now.get(), Timing | Clock | Music | Player)
    }

    /// Wakes up for the next second, or for the end of the timer while nobody sees it.
    fn wind(&self) {
        let ms = match (self.ring.get(), self.timer.get()) {
            (Some((_, t)), _) => if t.elapsed().as_secs() <= RINGS { 1000 } else { 20_000 },
            (_, Some(t)) if t.end != 0 => (if self.counts() { t.next(now()) } else { t.left(now()) }) + 3,
            _ => {
                let _ = unsafe { KillTimer(Some(self.hwnd), SECOND) };
                return;
            }
        };
        unsafe { SetTimer(Some(self.hwnd), SECOND, ms.max(10) as u32, None) };
    }

    /// Something about the music changed.
    pub fn media_changed(&self) {
        if self.on() {
            unsafe { SetTimer(Some(self.hwnd), ASK, 90, None) };
        }
    }

    /// The answer to `look_up`.
    pub fn song(&self, s: Option<Song>) {
        if !self.on() || !app().cfg().b("island.music", true) {
            return;
        }
        let old = self.song.replace(s);
        self.read.set(Instant::now());
        let song = self.song.borrow();
        let (was, is) = (old.as_ref().is_some_and(|s| s.playing), song.as_ref().is_some_and(|s| s.playing));
        if was && !is {
            self.stopped.set(Instant::now());
        }
        match song.as_ref() {
            Some(s) => {
                if old.as_ref().is_none_or(|o| o.cover != s.cover) {
                    self.tint.set(strongest(&s.cover));
                }
                // Players may give the name first and start a moment later, so only one that plays counts as shown.
                let name = (s.title.clone(), s.artist.clone());
                let new = is && self.named.replace(name.clone()) != name;
                if new && self.started.elapsed() > Duration::from_secs(3) {
                    self.brief.set(Some((Track, after(3200))));
                }
            }
            None => {
                if old.is_some() {
                    self.open.set(false);
                }
                self.brief.set(self.brief.get().filter(|b| b.0 != Track));
            }
        }
        drop(song);
        self.update();
        self.redraw();
    }

    /// The volume changed, by a key, a wheel or a program. Control Center has a slider for it, so not while that is open.
    pub fn volume_changed(&self) {
        let v = sys::volume();
        if !self.on() || self.volume.replace(v) == v || v.is_none() {
            return;
        }
        let busy = app().control.get().is_some_and(|c| c.open.get());
        if app().cfg().b("island.volume", true) && !busy && !self.open.get() {
            if self.now.get() != Volume {
                self.level.set(Spring { x: self.loudness(), v: 0.0 });
            }
            self.brief.set(Some((Volume, after(1700))));
            self.update();
            self.animate();
        }
    }

    fn loudness(&self) -> f32 {
        self.volume.get().map_or(0.0, |(p, m)| if m { 0.0 } else { p as f32 })
    }

    /// Every two seconds, and when Windows tells about the charger.
    pub fn tick(&self) {
        if !self.on() {
            return;
        }
        self.listen();
        self.power(sys::battery());
        if self.now.get() == Player {
            self.look_up(None); // the place in the song, when someone moved it
        }
        if self.ring.get().is_none() && self.timer.get().is_some_and(|t| t.left(now()) == 0) {
            self.second(); // it ended while the PC slept
        }
    }

    pub fn power(&self, b: sys::Battery) {
        let old = self.battery.replace(b);
        let low = !b.plugged && b.pct <= 20 && old.pct > 20;
        if self.on() && b.present && (b.plugged != old.plugged || low) && app().cfg().b("island.power", true) && !self.open.get() {
            self.brief.set(Some((Power, after(3000))));
            self.update();
        }
        if old != b && matches!(self.now.get(), Power | Panel) {
            self.redraw();
        }
    }

    /// A game or video has the whole screen.
    pub fn cover(&self, on: bool) {
        if self.covered.replace(on) != on && self.on() {
            self.open.set(false);
            self.brief.set(None);
            let _ = unsafe { ShowWindow(self.hwnd, if on { SW_HIDE } else { SW_SHOWNOACTIVATE }) };
            self.update();
        }
    }

    fn want(&self) -> Show {
        let song = self.song.borrow();
        if self.ring.get().is_some() {
            return Ring;
        }
        if self.open.get() {
            return if song.is_some() { Player } else if self.timer.get().is_some() { Clock } else { Panel };
        }
        if let Some((s, _)) = self.brief.get().filter(|b| b.1 > Instant::now()) {
            return s;
        }
        match song.as_ref() {
            // paused: stays a while, to press play again
            Some(s) if s.playing || self.stopped.get().elapsed() < Duration::from_secs(12) && self.started.elapsed() > Duration::from_secs(13) => Music,
            _ if self.timer.get().is_some() => Timing,
            _ if app().cfg().b("island.idle", true) => Idle,
            _ => Gone,
        }
    }

    /// Width and height for something to show.
    fn room(&self, s: Show) -> (f32, f32) {
        match s {
            Gone => (30.0, 0.0),
            Idle => (92.0, 22.0),
            Music => (184.0, 22.0),
            Track => (self.track_width(), 32.0),
            Volume | Power => (252.0, 32.0),
            Player => (364.0, self.player_height() + if self.timer.get().is_some() { 50.0 } else { 0.0 }),
            Timing => (if self.timer.get().is_some_and(|t| t.left(now()) > 3_600_000) { 156.0 } else { 136.0 }, 22.0),
            Clock | Ring => (300.0, 76.0),
            Panel => (300.0, match (self.battery.get().present, quick().is_empty()) {
                (true, false) => 104.0,
                (true, true) => 52.0,
                _ => 68.0,
            }),
        }
    }

    fn player_height(&self) -> f32 {
        if self.song.borrow().as_ref().is_some_and(|s| s.length > 1.0) { 150.0 } else { 122.0 }
    }

    /// The buttons of a state: left, top, right and bottom, with 0 in the middle of the pill and at its top.
    fn buttons(&self, s: Show) -> Vec<(Hit, D2D_RECT_F)> {
        let round = |x: f32, y: f32, r: f32| rect(x - r, y - r, x + r, y + r);
        let half = self.room(s).0 / 2.0;
        match s {
            Player => {
                let y = self.player_height() - 28.0;
                let mut v: Vec<_> = [Press::Back, Press::Toggle, Press::Next].into_iter().zip([-66.0, 0.0, 66.0]).map(|(p, x)| (Hit::Song(p), round(x, y, 24.0))).collect();
                if self.timer.get().is_some() {
                    v.extend([(Hit::Hold, round(half - 73.0, y + 50.0, 15.0)), (Hit::Cancel, round(half - 33.0, y + 50.0, 15.0))]);
                }
                v
            }
            Clock => vec![(Hit::Hold, round(40.0 - half, 38.0, 22.0)), (Hit::Cancel, round(92.0 - half, 38.0, 22.0))],
            Ring => vec![(Hit::Silence, round(40.0 - half, 38.0, 22.0)), (Hit::Again, round(92.0 - half, 38.0, 22.0))],
            Panel => {
                let (v, gap) = (quick(), 8.0);
                let (n, top) = (v.len() as f32, if self.battery.get().present { 50.0 } else { 16.0 });
                let w = (half * 2.0 - 32.0 - gap * (n - 1.0)) / n;
                v.into_iter().enumerate().map(|(i, s)| (Hit::Start(s), i as f32 * (w + gap) - half + 16.0)).map(|(h, l)| (h, rect(l, top, l + w, top + 38.0))).collect()
            }
            _ => vec![],
        }
    }

    fn track_width(&self) -> f32 {
        let (a, song) = (app(), self.song.borrow());
        let Some(s) = song.as_ref() else { return 184.0 };
        let wide = |t: &str, w| a.gfx.font(12.5, w).and_then(|f| text_width(&a.gfx, &f, t)).unwrap_or(120.0);
        (wide(&s.title, 600) + if s.artist.is_empty() { 0.0 } else { wide(&s.artist, 400) + 7.0 } + 84.0).clamp(184.0, 350.0)
    }

    /// Decides what to show now, and wakes up again when that will change.
    fn update(&self) {
        let s = self.want();
        if s != self.now.get() {
            self.was.set(self.now.replace(s));
            self.since.set(Instant::now());
            self.animate();
        }
        let next = self.brief.get().map(|b| b.1).filter(|t| *t > Instant::now());
        let rest = Duration::from_secs(12).saturating_sub(self.stopped.get().elapsed());
        let next = next.map(|t| t - Instant::now()).or((s == Music && !self.playing()).then_some(rest));
        unsafe {
            match next {
                Some(d) => SetTimer(Some(self.hwnd), END, d.as_millis() as u32 + 15, None),
                None => KillTimer(Some(self.hwnd), END).map_or(0, |_| 0),
            };
        }
        self.beats.set(moves(self.playing(), self.has_bars(s), self.covered.get()));
        self.wind();
    }

    /// In the small pill, the time of a timer takes the place of the bars.
    fn has_bars(&self, s: Show) -> bool {
        matches!(s, Track | Player) || s == Music && self.timer.get().is_none()
    }

    fn playing(&self) -> bool {
        self.song.borrow().as_ref().is_some_and(|s| s.playing)
    }

    fn animate(&self) {
        if !self.covered.get() && !self.pace.set(true) {
            self.last.set(Instant::now());
        }
    }

    fn redraw(&self) {
        if !self.pace.on() && !self.covered.get() {
            let _ = self.render();
        }
    }

    fn goal(&self) -> (f32, f32) {
        let (w, h) = self.room(self.now.get());
        // It swells a little under the mouse, to show that it can be pressed.
        if self.hover.get() && matches!(self.now.get(), Idle | Music | Timing) { (w + 10.0, h + 3.0) } else { (w, h) }
    }

    fn step(&self) {
        let now = Instant::now();
        let ms = ((now - self.last.replace(now)).as_secs_f32() * 1000.0).min(40.0);
        let ((mut w, mut h), to) = (self.size.get(), self.goal());
        w.step(to.0, ms);
        h.step(to.1, ms);
        let mut l = self.level.get();
        l.step(self.loudness(), ms);
        self.level.set(l);
        if w.rests(to.0) && h.rests(to.1) && l.rests(self.loudness()) && self.since.get().elapsed().as_millis() > 320 {
            (w, h) = (Spring { x: to.0, v: 0.0 }, Spring { x: to.1, v: 0.0 });
            self.level.set(Spring { x: self.loudness(), v: 0.0 });
            self.pace.set(false);
        }
        self.size.set((w, h));
        let _ = self.render();
    }

    /// The pill, in pixels of the window.
    fn body(&self) -> D2D_RECT_F {
        let (s, (w, h)) = (app().scale, self.size.get());
        let top = self.top();
        let (cx, w, h) = (W * s / 2.0, w.x.clamp(0.0, W) * s, h.x.clamp(0.0, H - 4.0) * s);
        rect(cx - w / 2.0, top, cx + w / 2.0, top + h)
    }

    /// The small pill is in the middle of the bar. Everything else grows down from there.
    fn top(&self) -> f32 {
        let s = app().scale;
        ((app().cfg().n("bar.height", 28.0, 20.0, 60.0) * s - 22.0 * s) / 2.0).max(2.0).round()
    }

    fn render(&self) -> Result<()> {
        let (a, surf) = (app(), self.surf.borrow());
        let Some(surf) = surf.as_ref() else { return Ok(()) };
        let (s, b) = (a.scale, self.body());
        let (h, age) = (b.bottom - b.top, self.since.get().elapsed().as_secs_f32());
        surf.draw(|rt| unsafe {
            if h < 1.0 {
                return Ok(());
            }
            let r = (h / 2.0).min(36.0 * s);
            let pill = D2D1_ROUNDED_RECT { rect: b, radiusX: r, radiusY: r };
            rt.FillRoundedRectangle(&pill, &brush(rt, rgba(0.0, 0.0, 0.0, 1.0))?);
            // The old goes quickly, then the new comes, a little smaller at first.
            for (show, alpha) in [(self.was.get(), 1.0 - age / 0.10), (self.now.get(), ((age - 0.07) / 0.20).min(1.0))] {
                if alpha <= 0.0 || matches!(show, Idle | Gone) {
                    continue;
                }
                let (w, h) = self.room(show);
                let k = if show == self.now.get() { 0.90 + 0.10 * (1.0 - (1.0 - alpha).powi(3)) } else { 1.0 };
                let mid = Vector2 { X: W * s / 2.0, Y: b.top };
                // While the pill is a little higher than its content, that stays in the middle.
                let more = if h < 40.0 { ((b.bottom - b.top) - h * s) / 2.0 } else { 0.0 };
                rt.SetTransform(&(Matrix3x2::translation(-mid.X, -mid.Y) * Matrix3x2::scale(k * s, k * s) * Matrix3x2::translation(mid.X, mid.Y + more)));
                let clip = |v: D2D_RECT_F| rect((v.left - mid.X) / (k * s) + mid.X, (v.top - mid.Y - more) / (k * s) + mid.Y, (v.right - mid.X) / (k * s) + mid.X, (v.bottom - mid.Y - more) / (k * s) + mid.Y);
                let layer = alpha < 1.0; // only while it fades: a layer costs much more than a clip
                if layer {
                    rt.PushLayer(&D2D1_LAYER_PARAMETERS { contentBounds: clip(b), maskTransform: Matrix3x2::identity(), opacity: alpha, ..Default::default() }, None);
                } else {
                    rt.PushAxisAlignedClip(&clip(b), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                }
                let r = self.content(rt, show, mid.X - w / 2.0, mid.Y, w, h);
                if layer { rt.PopLayer() } else { rt.PopAxisAlignedClip() }
                rt.SetTransform(&Matrix3x2::identity());
                r?;
            }
            // A hair of light, so it also has an edge on black.
            let e = D2D1_ROUNDED_RECT { rect: rect(b.left + 0.5, b.top + 0.5, b.right - 0.5, b.bottom - 0.5), radiusX: r - 0.5, radiusY: r - 0.5 };
            rt.DrawRoundedRectangle(&e, &brush(rt, rgba(1.0, 1.0, 1.0, 0.10))?, 1.0, None);
            Ok(())
        })?;
        let y = a.bar.get().map_or(0, |b| b.top());
        surf.present((a.sw - surf.w) / 2, y, 255)
    }

    /// Draws one state. All sizes are those of a screen at 100%, `x` and `y` are its corner.
    fn content(&self, rt: &ID2D1RenderTarget, show: Show, x: f32, y: f32, w: f32, h: f32) -> Result<()> {
        let g = &app().gfx;
        let white = brush(rt, rgba(1.0, 1.0, 1.0, 1.0))?;
        let grey = brush(rt, rgba(1.0, 1.0, 1.0, 0.58))?;
        let dark = brush(rt, rgba(0.23, 0.23, 0.24, 1.0))?; // solid: the parts of a symbol lie on top of each other
        let mid = y + h / 2.0;
        let bar = |l: f32, t: f32, r: f32, b: f32, c: &ID2D1SolidColorBrush| unsafe {
            let n = ((b - t) / 2.0).min((r - l) / 2.0);
            rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(l, t, r, b), radiusX: n, radiusY: n }, c)
        };
        let song = self.song.borrow();
        let song = song.as_ref();
        match show {
            Gone | Idle => {}
            Music => {
                self.cover_at(rt, song, x + 4.0, mid - 7.5, 15.0, 4.0)?;
                if self.timer.get().is_some() {
                    self.count(rt, 12.5, 600, x + w - 10.0, y, h)?;
                } else {
                    self.sound(rt, show, x, y, w, h)?;
                }
            }
            Track => {
                self.cover_at(rt, song, x + 6.0, mid - 10.0, 20.0, 5.0)?;
                self.sound(rt, show, x, y, w, h)?;
                if let Some(s) = song {
                    let (bold, thin) = (g.font_cut(12.5, 600)?, g.font_cut(12.5, 400)?);
                    let (l, r) = (x + 34.0, x + w - 40.0);
                    let n = text_width(g, &bold, &s.title)?.ceil() + 1.0;
                    text(rt, &bold, &s.title, rect(l, y, (l + n).min(r), y + h), &white, Align::Left);
                    if l + n + 7.0 < r - 10.0 {
                        text(rt, &thin, &s.artist, rect(l + n + 6.0, y, r, y + h), &grey, Align::Left);
                    }
                }
            }
            Volume => {
                let (p, mute) = self.volume.get().unwrap_or_default();
                let waves = if mute || p == 0 { 0 } else if p < 34 { 1 } else if p < 67 { 2 } else { 3 };
                sign(rt, Sign::Sound(waves), rect(x + 12.0, y, x + 32.0, y + h), 16.0, &white)?;
                let (l, r) = (x + 42.0, x + w - 48.0);
                bar(l, mid - 2.5, r, mid + 2.5, &dark);
                let to = l + (r - l) * (self.level.get().x / 100.0).clamp(0.0, 1.0);
                if to > l + 1.0 {
                    bar(l, mid - 2.5, to.max(l + 5.0), mid + 2.5, &white);
                }
                text(rt, &g.font(12.0, 600)?, &if mute { "Off".into() } else { format!("{p}%") }, rect(r, y, x + w - 14.0, y + h), &white, Align::Right);
            }
            Power => {
                let b = self.battery.get();
                let (label, c) = battery_words(b);
                let c = brush(rt, rgba(c[0], c[1], c[2], 1.0))?;
                text(rt, &g.font(12.5, 500)?, label, rect(x + 16.0, y, x + 140.0, y + h), &white, Align::Left);
                text(rt, &g.font(12.5, 600)?, &format!("{}%", b.pct), rect(x + 120.0, y, x + w - 48.0, y + h), &c, Align::Right);
                draw_battery(rt, x + w - 42.0, mid, 1.0, b, &c, true)?;
            }
            Player => {
                let Some(s) = song else { return Ok(()) };
                self.cover_at(rt, song, x + 18.0, y + 18.0, 52.0, 11.0)?;
                text(rt, &g.font_cut(14.5, 600)?, &s.title, rect(x + 82.0, y + 23.0, x + w - 54.0, y + 43.0), &white, Align::Left);
                text(rt, &g.font_cut(13.0, 400)?, &s.artist, rect(x + 82.0, y + 43.0, x + w - 54.0, y + 62.0), &grey, Align::Left);
                self.sound(rt, show, x, y, w, h)?;
                if s.length > 1.0 {
                    let (at, cy, f) = (self.place(s), y + 89.0, g.font(11.0, 500)?);
                    text(rt, &f, &clock(at), rect(x + 18.0, cy - 9.0, x + 62.0, cy + 9.0), &grey, Align::Left);
                    text(rt, &f, &format!("-{}", clock(s.length - at)), rect(x + w - 70.0, cy - 9.0, x + w - 18.0, cy + 9.0), &grey, Align::Right);
                    let (l, r) = (x + 62.0, x + w - 62.0);
                    bar(l, cy - 3.0, r, cy + 3.0, &dark);
                    bar(l, cy - 3.0, l + ((r - l) * (at / s.length) as f32).max(6.0), cy + 3.0, &white);
                }
                let cy = y + self.player_height() - 28.0;
                for (i, (z, n)) in [(Sign::Skip(false), 22.0), (if s.playing { Sign::Pause } else { Sign::Play }, 27.0), (Sign::Skip(true), 22.0)].into_iter().enumerate() {
                    let cx = x + w / 2.0 + (i as f32 - 1.0) * 66.0;
                    let can = [s.back, true, s.next][i];
                    if self.down.get() == Some(Hit::Song([Press::Back, Press::Toggle, Press::Next][i])) {
                        unsafe { rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: 21.0, radiusY: 21.0 }, &brush(rt, rgba(1.0, 1.0, 1.0, 0.16))?) };
                    }
                    sign(rt, z, rect(cx - 20.0, cy - 20.0, cx + 20.0, cy + 20.0), n, if can { &white } else { &dark })?;
                }
                if self.timer.get().is_some() {
                    let t = y + self.player_height();
                    unsafe { rt.FillRectangle(&rect(x + 18.0, t, x + w - 18.0, t + 1.0), &dark) };
                    let c = self.orange(rt)?;
                    sign(rt, Sign::Timer, rect(x + 18.0, t, x + 36.0, t + 44.0), 17.0, &c)?;
                    text(rt, &g.font(13.0, 500)?, "Timer", rect(x + 44.0, t, x + 100.0, t + 44.0), &grey, Align::Left);
                    self.count(rt, 19.0, 500, x + w - 104.0, t, 44.0)?;
                    self.knobs(rt, show, x + w / 2.0, y)?;
                }
            }
            Timing => {
                sign(rt, Sign::Timer, rect(x + 6.0, y, x + 22.0, y + h), 13.5, &self.orange(rt)?)?;
                self.count(rt, 12.5, 600, x + w - 10.0, y, h)?;
            }
            Clock => {
                self.knobs(rt, show, x + w / 2.0, y)?;
                let l = self.count(rt, 32.0, 400, x + w - 22.0, y, h)?;
                text(rt, &g.font(12.5, 500)?, if self.timer.get().is_some_and(|t| t.end == 0) { "Paused" } else { "Timer" }, rect(x + 118.0, y + 9.0, l - 8.0, y + h), &self.orange(rt)?, Align::Right);
            }
            Ring => {
                self.knobs(rt, show, x + w / 2.0, y)?;
                let n = self.ring.get().map_or(0, |r| r.0);
                text(rt, &g.font(16.0, 600)?, "Time Is Up", rect(x + 130.0, y + 17.0, x + w - 14.0, y + 39.0), &white, Align::Left);
                text(rt, &g.font(12.5, 400)?, &format!("Timer, {}", words(n)), rect(x + 130.0, y + 38.0, x + w - 14.0, y + 57.0), &grey, Align::Left);
            }
            Panel => {
                let b = self.battery.get();
                if b.present {
                    let (label, c) = battery_words(b);
                    let c = brush(rt, rgba(c[0], c[1], c[2], 1.0))?;
                    let (t, u) = (y + 15.0, y + 37.0);
                    let f = g.font(12.5, 500)?;
                    text(rt, &f, label, rect(x + 20.0, t, x + 120.0, u), &white, Align::Left);
                    if b.left > 0 {
                        let n = text_width(g, &f, label)?;
                        text(rt, &g.font(12.0, 400)?, &format!("{}:{:02} left", b.left / 60, b.left % 60), rect(x + 27.0 + n, t, x + 200.0, u), &grey, Align::Left);
                    }
                    text(rt, &g.font(12.5, 600)?, &format!("{}%", b.pct), rect(x + 180.0, t, x + w - 50.0, u), &c, Align::Right);
                    draw_battery(rt, x + w - 44.0, y + 26.0, 1.0, b, &c, true)?;
                }
                self.knobs(rt, show, x + w / 2.0, y)?;
            }
        }
        Ok(())
    }

    fn orange(&self, rt: &ID2D1RenderTarget) -> Result<ID2D1SolidColorBrush> {
        let a = if self.timer.get().is_some_and(|t| t.end == 0) { 0.60 } else { 1.0 }; // it stands still
        brush(rt, rgba(ORANGE[0], ORANGE[1], ORANGE[2], a))
    }

    /// The time that is left, up to `right`. Every digit is as wide as a 0, so nothing moves when a 1 comes. Gives its left end.
    fn count(&self, rt: &ID2D1RenderTarget, size: f32, weight: i32, right: f32, y: f32, h: f32) -> Result<f32> {
        let Some(t) = self.timer.get() else { return Ok(right) };
        let (g, ink) = (&app().gfx, self.orange(rt)?);
        let f = g.font(size, weight)?;
        let (wide, thin) = (text_width(g, &f, "0")?, text_width(g, &f, ":")?);
        let mut x = right;
        for c in clock(whole(t.left(now()))).chars().rev() {
            let n = if c == ':' { thin } else { wide };
            text(rt, &f, c.encode_utf8(&mut [0; 4]), rect(x - n - 6.0, y, x + 6.0, y + h), &ink, Align::Center);
            x -= n;
        }
        Ok(x)
    }

    /// The buttons that belong to timers. `cx` is the middle of the pill.
    fn knobs(&self, rt: &ID2D1RenderTarget, show: Show, cx: f32, y: f32) -> Result<()> {
        let g = &app().gfx;
        let still = self.timer.get().is_some_and(|t| t.end == 0);
        for (hit, r) in self.buttons(show) {
            let r = rect(cx + r.left, y + r.top, cx + r.right, y + r.bottom);
            let high = r.bottom - r.top;
            let (z, size, warm) = match hit {
                Hit::Song(_) => continue,
                Hit::Hold => (if still { Sign::Play } else { Sign::Pause }, 0.44, true),
                Hit::Cancel => (Sign::Cross, 0.36, false),
                Hit::Silence => (Sign::Cross, 0.36, true),
                Hit::Again => (Sign::Again, 0.44, false),
                Hit::Start(_) => (Sign::Timer, 0.37, true),
            };
            let k = if self.down.get() == Some(hit) { 1.5 } else { 1.0 };
            let back = if warm { rgba(0.27 * k, 0.17 * k, 0.03 * k, 1.0) } else { rgba(0.20 * k, 0.20 * k, 0.21 * k, 1.0) };
            let ink = brush(rt, if warm { rgba(ORANGE[0], ORANGE[1], ORANGE[2], 1.0) } else { rgba(1.0, 1.0, 1.0, 1.0) })?;
            unsafe { rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: high / 2.0, radiusY: high / 2.0 }, &brush(rt, back)?) };
            if let Hit::Start(s) = hit {
                let (f, t) = (g.font(13.0, 600)?, words(s));
                let n = text_width(g, &f, &t)?.ceil() + 1.0;
                let icon = if r.right - r.left > n + 34.0 { 20.0 } else { 0.0 };
                let l = (r.left + r.right - n - icon) / 2.0;
                if icon > 0.0 {
                    sign(rt, z, rect(l, r.top, l + 14.0, r.bottom), high * size, &ink)?;
                }
                text(rt, &f, &t, rect(l + icon - 1.0, r.top, l + icon + n + 1.0, r.bottom), &ink, Align::Center);
            } else {
                sign(rt, z, r, high * size, &ink)?;
            }
        }
        Ok(())
    }

    /// Where the song is now.
    fn place(&self, s: &Song) -> f64 {
        (s.at + if s.playing { self.read.get().elapsed().as_secs_f64() } else { 0.0 }).min(s.length)
    }

    /// The picture of the album, or a note when there is none.
    fn cover_at(&self, rt: &ID2D1RenderTarget, song: Option<&Song>, x: f32, y: f32, n: f32, r: f32) -> Result<()> {
        let place = rect(x, y, x + n, y + n);
        let shape = D2D1_ROUNDED_RECT { rect: place, radiusX: r, radiusY: r };
        match song.filter(|s| !s.cover.is_empty()) {
            Some(s) => unsafe {
                let p = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
                let b = rt.CreateBitmap(D2D_SIZE_U { width: COVER, height: COVER }, Some(s.cover.as_ptr().cast()), COVER * 4, &p)?;
                let k = n / COVER as f32;
                let b = rt.CreateBitmapBrush(&b, None, None)?;
                b.SetTransform(&(Matrix3x2::scale(k, k) * Matrix3x2::translation(x, y)));
                rt.FillRoundedRectangle(&shape, &b);
            },
            None => {
                unsafe { rt.FillRoundedRectangle(&shape, &brush(rt, rgba(1.0, 1.0, 1.0, 0.18))?) };
                sign(rt, Sign::Note, place, n * 0.62, &brush(rt, rgba(1.0, 1.0, 1.0, 0.85))?)?;
            }
        }
        Ok(())
    }

    /// The left end, the middle and the height of the bars, in a state that has its corner at 0, 0.
    fn bars_at(show: Show, w: f32, h: f32) -> (f32, f32, f32) {
        match show {
            Player => (w - 42.0, 44.0, 20.0),
            Track => (w - 30.0, h / 2.0, 13.0),
            _ => (w - 24.0, h / 2.0, 11.0),
        }
    }

    /// The next beat: only the bars are drawn anew, and once a second the time in the player.
    fn beat(&self) -> Result<()> {
        let show = self.now.get();
        if self.pace.on() || self.covered.get() || !self.has_bars(show) {
            return Ok(());
        }
        let second = self.started.elapsed().as_secs();
        if show == Player && self.told.replace(second) != second {
            return self.render();
        }
        let (s, b, surf) = (app().scale, self.body(), self.surf.borrow());
        let Some(surf) = surf.as_ref() else { return Ok(()) };
        let (w, h) = self.room(show);
        let (l, mid, high) = Self::bars_at(show, w, h);
        let (x, y) = (W * s / 2.0 - w / 2.0 * s, b.top + if show == Player { 0.0 } else { ((b.bottom - b.top) - h * s) / 2.0 });
        let r = RECT { left: (x + (l - 1.0) * s) as i32, top: (y + (mid - high / 2.0 - 1.0) * s) as i32, right: (x + (l + high * 1.2) * s) as i32, bottom: (y + (mid + high / 2.0 + 2.0) * s) as i32 };
        let r = RECT { left: r.left.max(0), top: r.top.max(0), right: r.right.min(surf.w), bottom: r.bottom.min(surf.h) };
        let to = surf.canvas();
        to.set(r.left, r.top, r.right, r.bottom, pixel(rgba(0.0, 0.0, 0.0, 1.0)));
        for (l, t, r, b) in self.each_bar(l, mid, high) {
            to.bar(x + l * s, y + t * s, x + r * s, y + b * s, self.tint.get());
        }
        surf.patch(r)
    }

    /// Left, top, right and bottom of the four bars at this moment.
    fn each_bar(&self, x: f32, mid: f32, high: f32) -> [(f32, f32, f32, f32); 4] {
        let all = if self.playing() { bars(self.started.elapsed().as_secs_f32()) } else { [0.0; 4] };
        let n = high * 0.18;
        std::array::from_fn(|i| {
            let (l, t) = (x + i as f32 * n * 1.75, (all[i] * high).max(n) / 2.0);
            (l, mid - t, l + n, mid + t)
        })
    }

    /// Four bars that move while music plays, in the colour of the cover.
    fn sound(&self, rt: &ID2D1RenderTarget, show: Show, x: f32, y: f32, w: f32, h: f32) -> Result<()> {
        let (l, mid, high) = Self::bars_at(show, w, h);
        let (x, mid) = (x + l, y + mid);
        let c = self.tint.get();
        let ink = brush(rt, rgba(c[0], c[1], c[2], 1.0))?;
        for (l, t, r, b) in self.each_bar(x, mid, high) {
            unsafe { rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(l, t, r, b), radiusX: (r - l) / 2.0, radiusY: (r - l) / 2.0 }, &ink) };
        }
        Ok(())
    }

    /// The button at a point of the window.
    fn button(&self, l: LPARAM) -> Option<Hit> {
        let s = app().scale;
        let (x, y) = ((lo(l) as f32 - W * s / 2.0) / s, (hi(l) as f32 - self.body().top) / s);
        self.buttons(self.now.get()).into_iter().find(|(_, r)| x >= r.left && x < r.right && y >= r.top && y < r.bottom).map(|b| b.0)
    }

    /// The menu after a right-click. With music on, this is the way to a new timer.
    fn context(&self) {
        let (a, b) = (app(), self.body());
        let island = |f: fn(&Island)| move || if let Some(i) = app().island.get() { f(i) };
        let mut v = match self.timer.get() {
            Some(t) => vec![Item::new(if t.end == 0 { "Resume Timer" } else { "Pause Timer" }, island(Self::hold)), Item::new("Cancel Timer", island(Self::cancel))],
            None => quick().into_iter().map(|s| Item::new(&format!("Timer, {}", words(s)), move || if let Some(i) = app().island.get() { i.start(s) })).collect(),
        };
        if !v.is_empty() {
            v.push(Item::line());
        }
        v.push(Item::new("Island Settings...", || settings::open(settings::ISLAND)));
        let (x, y) = ((a.sw as f32 - W * a.scale) / 2.0 + b.left, a.bar.get().map_or(0, |b| b.top()) as f32 + b.bottom + 6.0 * a.scale);
        let _ = a.menu().show(At::Below(x as i32, y as i32), v);
    }

    /// Brings the program that plays to the front.
    fn visit(&self) {
        let Some(id) = self.song.borrow().as_ref().map(|s| s.app.to_lowercase()) else { return };
        let stem = |s: &str| s.rsplit(['\\', '/']).next().unwrap_or(s).trim_end_matches(".exe").to_lowercase();
        let of = |h: &HWND| app().entry(*h).is_some_and(|e| e.id.eq_ignore_ascii_case(&id) || stem(&e.target) == stem(&id));
        if let Some(h) = apps::windows().into_iter().find(of) {
            apps::activate(h);
        }
    }

    fn click(&self, l: LPARAM) {
        let hit = self.button(l);
        match (self.now.get(), hit) {
            (_, Some(Hit::Song(p))) => return self.look_up(Some(p)),
            (_, Some(Hit::Start(s))) => return self.start(s), // stays open: now with the buttons for it
            (_, Some(Hit::Hold)) => return self.hold(),
            (_, Some(Hit::Cancel)) => return self.cancel(),
            (Ring, h) => {
                let n = self.ring.get().map_or(0, |r| r.0);
                self.quiet();
                if h == Some(Hit::Again) { self.start(n) } else { self.update() }
                return;
            }
            (Clock | Panel, _) => {
                self.open.set(false);
                return self.update();
            }
            _ => {}
        }
        if self.now.get() != Player {
            if self.song.borrow().is_some() || self.timer.get().is_some() || self.battery.get().present || !quick().is_empty() {
                self.open.set(true);
                self.look_up(None);
                self.update();
            } else {
                // Nothing to open: only a small bounce.
                let (mut w, mut h) = self.size.get();
                (w.v, h.v) = (w.v + 190.0, h.v + 55.0);
                self.size.set((w, h));
                self.animate();
            }
            return;
        }
        let (s, b) = (app().scale, self.body());
        if (hi(l) as f32 - b.top) / s < 76.0 {
            self.open.set(false);
            self.update();
            self.visit();
        }
    }

    pub fn describe(&self) -> String {
        let (s, b) = (self.song.borrow(), self.body());
        let y = app().bar.get().map_or(0, |b| b.top()) as f32;
        let x = (app().sw - self.surf.borrow().as_ref().map_or(0, |s| s.w)) as f32 / 2.0;
        let mut t = format!("volume={}\nmuted={}\non={}\nshow={:?}\nbody={:.0} {:.0} {:.0} {:.0}\nmoving={}\nloud={}\n", self.volume.get().map_or(0, |v| v.0), self.volume.get().is_some_and(|v| v.1), self.on(), self.now.get(), b.left + x, b.top + y, b.right + x, b.bottom + y, self.pace.on(), self.loud.get());
        if let Some(c) = self.timer.get() {
            t += &format!("timer={}\nleft={}\npaused={}\n", c.total, clock(whole(c.left(now()))), c.end == 0);
        }
        for (h, r) in self.buttons(self.now.get()) {
            let at = |v: f32, w: f32| ((v + w) / 2.0 * app().scale) as i32;
            t += &format!("button {h:?}={} {}\n", app().sw / 2 + at(r.left, r.right), (b.top + y) as i32 + at(r.top, r.bottom));
        }
        if let Some(s) = s.as_ref() {
            t += &format!("title={}\nartist={}\napp={}\nplaying={}\nat={:.1}\nlength={:.1}\ncover={}\nback={}\nnext={}\n", s.title, s.artist, s.app, s.playing, self.place(s), s.length, !s.cover.is_empty(), s.back, s.next);
        }
        t
    }
}

impl Win for Island {
    fn msg(&self, h: HWND, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        match m {
            STEP => {
                if self.pace.on() {
                    self.step();
                }
                self.pace.done();
            }
            BEAT => {
                if self.beats.on() {
                    let _ = self.beat();
                }
                self.beats.done();
            }
            WM_TIMER => match w.0 {
                END => self.update(),
                SECOND => self.second(),
                ASK => {
                    let _ = unsafe { KillTimer(Some(h), ASK) };
                    self.look_up(None);
                }
                _ => {
                    let _ = unsafe { KillTimer(Some(h), LEAVE) };
                    if !self.hover.get() && self.open.replace(false) {
                        self.update();
                    }
                }
            },
            WM_MOUSEMOVE => {
                let mut p = POINT::default();
                let r = self.surf.borrow().as_ref().map_or(0, |s| s.w);
                let real = unsafe { GetCursorPos(&mut p) }.is_ok() && (p.x - (app().sw - r) / 2 - lo(l)).abs() < 24;
                self.real.set(real); // a test sends messages without the real mouse
                if real && !self.hover.replace(true) {
                    let _ = unsafe { TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }) };
                    self.animate();
                }
            }
            WM_MOUSELEAVE => {
                self.hover.set(false);
                self.down.set(None);
                self.animate();
                if self.real.get() {
                    unsafe { SetTimer(Some(h), LEAVE, 550, None) };
                }
            }
            WM_LBUTTONDOWN => {
                self.down.set(self.button(l));
                self.redraw();
            }
            WM_LBUTTONUP => {
                self.down.set(None);
                self.click(l);
                self.redraw();
            }
            WM_RBUTTONUP => self.context(),
            WM_MOUSEWHEEL => sys::change_volume(if (w.0 >> 16) as i16 > 0 { 4 } else { -4 }),
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spring_comes_to_rest_with_little_overshoot() {
        let (mut s, mut top) = (Spring::default(), 0.0f32);
        for _ in 0..60 {
            s.step(100.0, 16.0);
            top = top.max(s.x);
        }
        assert!(s.rests(100.0) && top > 100.0 && top < 106.0, "{top}");
    }

    #[test]
    fn the_bars_rest_when_nothing_plays_or_nobody_sees_them() {
        assert!(moves(true, true, false));
        assert!(!moves(false, true, false)); // paused, or no player
        assert!(!moves(true, false, false)); // the island shows something else
        assert!(!moves(true, true, true)); // behind a full screen
    }

    #[test]
    fn a_timer_counts_whole_seconds_and_can_stand_still() {
        let t = Countdown::new(300, 1_000_000);
        let shows = |t: &Countdown, at| clock(whole(t.left(at)));
        assert_eq!([0, 1, 999, 1000, 1001, 299_999, 300_000, 900_000].map(|m| shows(&t, 1_000_000 + m)), ["5:00", "5:00", "5:00", "4:59", "4:59", "0:01", "0:00", "0:00"]);
        assert_eq!([0, 1, 999, 1000].map(|m| t.next(1_000_000 + m)), [1000, 999, 1, 1000]);
        assert_eq!(shows(&t, 1), "5:00"); // the PC's clock was set back
        let p = t.hold(1_060_500);
        assert_eq!((p.end, p.left, shows(&p, 9_000_000).as_str()), (0, 239_500, "4:00"));
        let q = p.hold(2_000_000);
        assert_eq!((q.end, q.left(2_000_000)), (2_239_500, 239_500));
    }

    #[test]
    fn a_timer_is_kept_in_a_file() {
        for t in [Countdown::new(1500, 77), Countdown::new(60, 5).hold(1000)] {
            assert_eq!(Countdown::read(&t.write()), Some(t));
        }
        for s in ["", "5", "0 1 0", "60 0 0", "60 x 1", "99999999 1 1"] {
            assert_eq!(Countdown::read(s), None, "{s}");
        }
    }

    #[test]
    fn quick_timers_are_read_and_named() {
        assert_eq!(minutes("5 10, 25"), [300, 600, 1500]);
        assert_eq!(minutes("0 1 2 3 4 5 9999"), [60, 120, 180, 240]);
        assert!(minutes("").is_empty());
        assert_eq!([10, 300, 3600, 5400, 90].map(words), ["10 sec", "5 min", "1 h", "1 h 30", "1:30"]);
    }

    #[test]
    fn times_are_written_as_players_do() {
        assert_eq!([clock(0.0), clock(65.9), clock(3725.0), clock(-1.0)], ["0:00", "1:05", "1:02:05", "0:00"]);
    }

    #[test]
    fn bars_take_the_colour_of_the_cover() {
        let of = |c: [u8; 4]| strongest(&c.repeat(400));
        let red = of([20, 20, 200, 255]);
        assert!(red[0] > 0.95 && red[1] < 0.35);
        assert_eq!(of([90, 90, 90, 255]), [0.92; 3]);
        assert_eq!(strongest(&[]), [0.92; 3]);
        for t in 0..200 {
            assert!(bars(t as f32 * 0.1).iter().all(|v| (0.2..=1.0).contains(v)));
        }
    }
}
