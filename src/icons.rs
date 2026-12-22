//! App icons on matching rounded tiles, shared by the dock and the search window.
use crate::{
    app::app,
    apps::{self, Pixels},
    gfx::*,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    sync::{
        OnceLock,
        mpsc::{Sender, channel},
    },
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
    art: RefCell<HashMap<String, Option<Art>>>,
    tiles: RefCell<HashMap<String, (f32, ID2D1Bitmap)>>, // finished tiles, drawn once and then only scaled
    max: Cell<f32>,                                      // largest size a tile is shown at
}

type Job = (isize, String, i32);

/// Icons come from disk, so one helper thread loads them and posts the result to the window that asked.
fn loader() -> &'static Sender<Job> {
    static S: OnceLock<Sender<Job>> = OnceLock::new();
    S.get_or_init(|| {
        let (tx, jobs) = channel::<Job>();
        std::thread::spawn(move || unsafe {
            let _ = OleInitialize(None);
            for (to, id, px) in jobs {
                let r = Box::into_raw(Box::new((id.clone(), apps::icon(&id, px))));
                if PostMessageW(Some(HWND(to as *mut _)), LOADED, WPARAM(0), LPARAM(r as isize)).is_err() {
                    drop(Box::from_raw(r));
                }
            }
        });
        tx
    })
}

impl Icons {
    pub fn new(owner: HWND) -> Self {
        Self { owner, art: Default::default(), tiles: Default::default(), max: Cell::new(0.0) }
    }

    pub fn clear(&self) {
        self.art.borrow_mut().clear();
        self.tiles.borrow_mut().clear();
    }

    /// Finished tiles belong to one drawing surface, so a new surface needs new ones.
    pub fn new_surface(&self) {
        self.tiles.borrow_mut().clear();
    }

    pub fn want(&self, id: &str, px: i32) {
        self.max.set(px as f32);
        if id == APPS || id.is_empty() || self.art.borrow().contains_key(id) {
            return;
        }
        self.art.borrow_mut().insert(id.into(), None);
        let _ = loader().send((self.owner.0 as isize, id.into(), px));
    }

    /// Takes the picture out of a LOADED message.
    pub fn loaded(&self, l: LPARAM) {
        let (id, px) = *unsafe { Box::from_raw(l.0 as *mut (String, Option<Pixels>)) };
        // Ignore icons nobody waits for any more, for example after the search window closed.
        let wanted = self.art.borrow().contains_key(&id);
        if let (Some(px), true) = (px, wanted) {
            let a = Art { pale: is_pale(&px), full: fills_square(&px), px };
            self.art.borrow_mut().insert(id, Some(a));
        }
    }

    pub fn paint(&self, rt: &ID2D1RenderTarget, id: &str, x: f32, y: f32, s: f32, light: bool) -> Result<()> {
        if id != APPS && !matches!(self.art.borrow().get(id), Some(Some(_))) {
            let rr = D2D1_ROUNDED_RECT { rect: rect(x, y, x + s, y + s), radiusX: s * 0.225, radiusY: s * 0.225 };
            unsafe { rt.FillRoundedRectangle(&rr, &brush(rt, app().ink(0.12))?) }; // still loading
            return Ok(());
        }
        if self.tiles.borrow().get(id).is_none_or(|t| t.0 + 1.0 < s) {
            let n = self.max.get().max(s).ceil();
            let bmp = unsafe {
                let own = rt.CreateCompatibleRenderTarget(Some(&D2D_SIZE_F { width: n, height: n }), None, None, D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE)?;
                own.BeginDraw();
                own.Clear(None);
                let r = self.tile(&own.cast()?, id, 0.0, 0.0, n, light);
                own.EndDraw(None, None)?;
                r?;
                own.GetBitmap()?
            };
            self.tiles.borrow_mut().insert(id.into(), (n, bmp));
        }
        let tiles = self.tiles.borrow();
        unsafe { rt.DrawBitmap(&tiles[id].1, Some(&rect(x, y, x + s, y + s)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None) };
        Ok(())
    }

    /// Draws one finished tile: background, picture and edge.
    fn tile(&self, rt: &ID2D1RenderTarget, id: &str, x: f32, y: f32, s: f32, light: bool) -> Result<()> {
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
            let art = self.art.borrow();
            let Some(Some(p)) = art.get(id) else { return Ok(()) };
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
