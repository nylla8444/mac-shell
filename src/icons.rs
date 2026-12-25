//! App icons on matching rounded tiles, shared by the dock and the search window.
use crate::{
    app::app,
    apps::{self, Pixels},
    gfx::*,
};
use std::{
    cell::RefCell,
    collections::HashMap,
    io::{self, Read, Write},
    process::{Child, Command, Stdio},
    sync::{
        OnceLock,
        mpsc::{RecvTimeoutError, Sender, channel},
    },
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        },
        System::Ole::OleInitialize,
        UI::WindowsAndMessaging::*,
    },
    core::*,
};
use windows_numerics::{Matrix3x2, Vector2};

pub const BIN: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";
pub const APPS: &str = "mac-shell:apps";
pub const LOADED: u32 = WM_APP + 1;

struct Art {
    px: Pixels,
    pale: bool, // nearly white, so it needs a dark tile to be visible
    full: bool, // the picture already fills its square, so it needs no tile behind it
}

pub struct Icons {
    owner: HWND,
    tiles: RefCell<HashMap<String, Tile>>,
}

/// One finished tile. The original picture is dropped as soon as the tile is drawn.
#[derive(Default)]
struct Tile {
    size: i32, // largest size asked for
    pic: Option<Sprite>,
}

type Job = (isize, String, i32);

/// Icons come from disk, so one thread asks for them and posts the result to the window that wants it.
fn loader() -> &'static Sender<Job> {
    static S: OnceLock<Sender<Job>> = OnceLock::new();
    S.get_or_init(|| {
        let (tx, jobs) = channel::<Job>();
        std::thread::spawn(move || {
            let mut helper: Option<Helper> = None;
            loop {
                let next = if helper.is_some() { jobs.recv_timeout(Duration::from_secs(1)) } else { jobs.recv().map_err(Into::into) };
                let (to, id, px) = match next {
                    Ok(j) => j,
                    Err(RecvTimeoutError::Timeout) => {
                        helper = None;
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                };
                let mut pic = None;
                for _ in 0..2 {
                    // A broken icon handler can only take the helper down. Try once more with a new one.
                    match helper.take().map_or_else(Helper::start, Ok).and_then(|mut h| h.ask(&id, px).map(|p| (h, p))) {
                        Ok((h, p)) => {
                            (helper, pic) = (Some(h), p);
                            break;
                        }
                        Err(_) => continue,
                    }
                }
                let r = Box::into_raw(Box::new((id, px, pic)));
                if unsafe { PostMessageW(Some(HWND(to as *mut _)), LOADED, WPARAM(0), LPARAM(r as isize)) }.is_err() {
                    drop(unsafe { Box::from_raw(r) });
                }
            }
        });
        tx
    })
}

/// Windows' icon code keeps some 50 MB after reading many icons and never returns it. So it runs in a second,
/// short-lived copy of this program ("mac-shell icons"), and everything is free again once that has closed.
struct Helper(Child);

impl Helper {
    fn start() -> io::Result<Self> {
        Command::new(std::env::current_exe()?).arg("icons").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map(Self)
    }

    fn ask(&mut self, id: &str, px: i32) -> io::Result<Option<Pixels>> {
        let (Some(to), Some(from)) = (self.0.stdin.as_mut(), self.0.stdout.as_mut()) else { return Err(io::ErrorKind::BrokenPipe.into()) };
        writeln!(to, "{px} {id}")?;
        let mut n = [0; 4];
        from.read_exact(&mut n)?;
        let size = u32::from_le_bytes(n);
        if size == 0 || size > 4096 {
            return Ok(None);
        }
        let mut data = vec![0; (size * size * 4) as usize];
        from.read_exact(&mut data)?;
        Ok(Some(Pixels { size, data }))
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The helper's side: one icon per line until the other end closes.
pub fn serve() {
    let _ = unsafe { OleInitialize(None) };
    let mut out = io::stdout().lock();
    for line in io::stdin().lines().map_while(|l| l.ok()) {
        let Some((px, id)) = line.split_once(' ') else { continue };
        let px = px.parse().unwrap_or(64);
        let sent = match apps::icon(id, px).map(|p| shrink(p, px)) {
            Some(p) => out.write_all(&p.size.to_le_bytes()).and_then(|_| out.write_all(&p.data)),
            None => out.write_all(&[0; 4]),
        };
        if sent.and_then(|_| out.flush()).is_err() {
            return;
        }
    }
}

impl Icons {
    pub fn new(owner: HWND) -> Self {
        Self { owner, tiles: Default::default() }
    }

    pub fn clear(&self) {
        *self.tiles.borrow_mut() = HashMap::new();
    }

    /// Asks for every icon again, after the look changed. The old ones stay until the new ones are ready.
    pub fn renew(&self) {
        self.tiles.borrow_mut().values_mut().for_each(|t| t.size = 0);
    }

    /// Asks for an icon that will be shown at most `px` pixels large.
    pub fn want(&self, id: &str, px: i32) {
        let mut tiles = self.tiles.borrow_mut();
        if tiles.get(id).is_some_and(|t| t.size >= px) {
            return;
        }
        let t = tiles.entry(id.into()).or_default();
        t.size = px;
        if id.is_empty() || id == APPS {
            t.pic = self.draw(px, id, None).ok();
        } else {
            let _ = loader().send((self.owner.0 as isize, id.into(), px));
        }
    }

    /// Takes the picture out of a LOADED message.
    pub fn loaded(&self, l: LPARAM) {
        let (id, size, px) = *unsafe { Box::from_raw(l.0 as *mut (String, i32, Option<Pixels>)) };
        // Ignore icons nobody waits for any more, for example after the search window closed.
        let wanted = self.tiles.borrow().get(&id).is_some_and(|t| t.size == size);
        if let (Some(px), true) = (px, wanted) {
            let art = Art { pale: is_pale(&px), full: fills_square(&px), px };
            if let Ok(pic) = self.draw(size, &id, Some(&art)) {
                self.tiles.borrow_mut().insert(id, Tile { size, pic: Some(pic) });
            }
        }
    }

    fn draw(&self, n: i32, id: &str, art: Option<&Art>) -> Result<Sprite> {
        app().gfx.sprite(n, n, |rt| self.tile(rt, id, art, 0.0, 0.0, n as f32, app().light()))
    }

    pub fn paint(&self, to: &Canvas, id: &str, x: f32, y: f32, s: f32) {
        self.want("", s.ceil() as i32); // the empty tile stands in while an icon loads
        let _ = self.ready(to, id, x, y, s) || self.ready(to, "", x, y, s);
    }

    /// Paints an icon only if it has been loaded.
    pub fn ready(&self, to: &Canvas, id: &str, x: f32, y: f32, s: f32) -> bool {
        let tiles = self.tiles.borrow();
        let pic = tiles.get(id).and_then(|t| t.pic.as_ref());
        if let Some(p) = pic {
            to.put(p, x, y, s, s);
        }
        pic.is_some()
    }

    /// Draws one finished tile: background, picture and edge.
    fn tile(&self, rt: &ID2D1RenderTarget, id: &str, art: Option<&Art>, x: f32, y: f32, s: f32, light: bool) -> Result<()> {
        let plates = app().cfg().b("dock.icon_plates", true);
        let rr = D2D1_ROUNDED_RECT { rect: rect(x, y, x + s, y + s), radiusX: s * 0.225, radiusY: s * 0.225 };
        unsafe {
            if id == APPS {
                // Our own drawing: a grid of coloured dots.
                rt.FillRoundedRectangle(&rr, &vertical(rt, y, s, [0.98, 0.98, 1.0], [0.88, 0.89, 0.93])?);
                let cols = [(1.0, 0.27, 0.23), (1.0, 0.62, 0.04), (0.2, 0.78, 0.35), (0.04, 0.52, 1.0), (0.69, 0.32, 0.87), (1.0, 0.8, 0.0), (0.35, 0.78, 0.98), (1.0, 0.22, 0.45), (0.55, 0.55, 0.6)];
                for (i, c) in cols.iter().enumerate() {
                    let (cx, cy) = (x + s * (0.27 + 0.23 * (i % 3) as f32), y + s * (0.27 + 0.23 * (i / 3) as f32));
                    let q = s * 0.08;
                    rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(cx - q, cy - q, cx + q, cy + q), radiusX: q * 0.55, radiusY: q * 0.55 }, &brush(rt, rgba(c.0, c.1, c.2, 1.0))?);
                }
                return rim(rt, &rr, light);
            }
            let Some(p) = art else {
                rt.FillRoundedRectangle(&rr, &brush(rt, app().ink(0.12))?); // still loading
                return Ok(());
            };
            let n = p.px.size;
            let bmp = &rt.CreateBitmap(
                    D2D_SIZE_U { width: n, height: n },
                    Some(p.px.data.as_ptr() as *const _),
                    n * 4,
                    &D2D1_BITMAP_PROPERTIES {
                        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                        dpiX: 96.0,
                        dpiY: 96.0,
                    },
                )?;
            let draw = |i: f32| rt.DrawBitmap(bmp, Some(&rect(x + i, y + i, x + s - i, y + s - i)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            if !plates || id == BIN {
                draw(0.0);
            } else if p.full {
                let k = s / p.px.size as f32;
                let b = rt.CreateBitmapBrush(bmp, None, None)?;
                b.SetInterpolationMode(D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
                b.SetTransform(&(Matrix3x2::scale(k, k) * Matrix3x2::translation(x, y)));
                rt.FillRoundedRectangle(&rr, &b);
                rim(rt, &rr, light)?;
            } else {
                let (hi, lo) = if p.pale { ([0.24, 0.24, 0.26], [0.13, 0.13, 0.15]) } else { ([1.0, 1.0, 1.0], [0.90, 0.91, 0.94]) };
                rt.FillRoundedRectangle(&rr, &vertical(rt, y, s, hi, lo)?);
                draw(s * 0.14);
                rim(rt, &rr, light)?;
            }
        }
        Ok(())
    }
}

/// Halves a picture until it is less than twice the size it is needed in. That keeps small icons crisp
/// and saves memory: Windows often hands out 256 pixels where 60 are shown.
fn shrink(mut p: Pixels, px: i32) -> Pixels {
    while p.size >= 2 * px.max(8) as u32 && p.size % 2 == 0 {
        let (n, h) = (p.size as usize, p.size as usize / 2);
        let mut d = Vec::with_capacity(h * h * 4);
        for y in 0..h {
            for x in 0..h {
                for c in 0..4 {
                    let at = |i: usize, j: usize| p.data[((2 * y + j) * n + 2 * x + i) * 4 + c] as u32;
                    d.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8);
                }
            }
        }
        p = Pixels { size: h as u32, data: d };
    }
    p
}

/// Bright top edge and dark outline, like a cut piece of glass.
fn rim(rt: &ID2D1RenderTarget, rr: &D2D1_ROUNDED_RECT, light: bool) -> Result<()> {
    unsafe {
        rt.DrawRoundedRectangle(rr, &brush(rt, rgba(0.0, 0.0, 0.0, if light { 0.14 } else { 0.3 }))?, 1.0, None);
        let i = D2D1_ROUNDED_RECT { rect: rect(rr.rect.left + 1.0, rr.rect.top + 1.0, rr.rect.right - 1.0, rr.rect.bottom - 1.0), radiusX: rr.radiusX - 1.0, radiusY: rr.radiusY - 1.0 };
        rt.DrawRoundedRectangle(&i, &brush(rt, rgba(1.0, 1.0, 1.0, 0.35))?, 1.0, None);
    }
    Ok(())
}

fn vertical(rt: &ID2D1RenderTarget, y: f32, s: f32, a: [f32; 3], b: [f32; 3]) -> Result<ID2D1LinearGradientBrush> {
    let stop = |p: f32, c: [f32; 3]| D2D1_GRADIENT_STOP { position: p, color: rgba(c[0], c[1], c[2], 1.0) };
    unsafe {
        let st = rt.CreateGradientStopCollection(&[stop(0.0, a), stop(1.0, b)], D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
        rt.CreateLinearGradientBrush(
            &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: 0.0, Y: y }, endPoint: Vector2 { X: 0.0, Y: y + s } },
            None,
            &st,
        )
    }
}

/// True when almost every visible pixel is close to white.
fn is_pale(p: &Pixels) -> bool {
    let (mut seen, mut white) = (0u32, 0u32);
    for c in p.data.chunks_exact(4).filter(|c| c[3] > 128) {
        seen += 1;
        // Colours are stored multiplied by their opacity.
        white += c[..3].iter().all(|v| *v as u32 * 255 >= 225 * c[3] as u32) as u32;
    }
    seen > 0 && white * 100 >= seen * 90
}

/// True when the outer edge of the picture is solid, so it should fill the tile itself.
fn fills_square(p: &Pixels) -> bool {
    let n = p.size as usize;
    if n < 16 {
        return false;
    }
    let i = n / 12;
    let solid = |x: usize, y: usize| p.data[(y * n + x) * 4 + 3] > 230;
    let (mut hit, mut all) = (0, 0);
    for k in (n / 4..n * 3 / 4).step_by(2) {
        for (x, y) in [(k, i), (k, n - 1 - i), (i, k), (n - 1 - i, k)] {
            all += 1;
            hit += solid(x, y) as usize;
        }
    }
    hit * 100 >= all * 92 && [(i, i), (n - 1 - i, i), (i, n - 1 - i), (n - 1 - i, n - 1 - i)].iter().filter(|c| solid(c.0, c.1)).count() >= 3
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_icons_are_made_smaller() {
        let p = shrink(Pixels { size: 256, data: [10, 20, 30, 40].repeat(256 * 256) }, 60);
        assert_eq!((p.size, p.data.len()), (64, 64 * 64 * 4));
        assert_eq!(p.data[..4], [10, 20, 30, 40]);
        assert_eq!(shrink(p, 60).size, 64); // already small enough
    }
}
