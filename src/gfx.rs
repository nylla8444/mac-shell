//! Drawing: Direct2D in software mode onto a 32-bit bitmap, shown with a layered window.
//! No Direct3D device is created, which keeps the memory of this process small.
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::*,
            Gdi::*,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::*,
};

pub struct Gfx {
    pub d2d: ID2D1Factory,
    pub dw: IDWriteFactory,
}

impl Gfx {
    pub fn new() -> Result<Self> {
        unsafe {
            Ok(Self {
                d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                dw: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
            })
        }
    }

    pub fn font(&self, size: f32, weight: i32) -> Result<IDWriteTextFormat> {
        unsafe {
            self.dw.CreateTextFormat(
                w!("Segoe UI Variable Text"),
                None,
                DWRITE_FONT_WEIGHT(weight),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-us"),
            )
        }
    }
}

pub fn rgba(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

pub fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: l, top: t, right: r, bottom: b }
}

/// A pixel buffer tied to one layered window.
pub struct Surface {
    pub hwnd: HWND,
    pub w: i32,
    pub h: i32,
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    rt: ID2D1DCRenderTarget,
}

impl Surface {
    pub fn new(gfx: &Gfx, hwnd: HWND, w: i32, h: i32) -> Result<Self> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let old = SelectObject(dc, bmp.into());
            let rt = gfx.d2d.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            })?;
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            Ok(Self { hwnd, w, h, dc, bmp, old, rt })
        }
    }

    pub fn draw(&self, f: impl FnOnce(&ID2D1RenderTarget) -> Result<()>) -> Result<()> {
        unsafe {
            self.rt.BindDC(self.dc, &RECT { left: 0, top: 0, right: self.w, bottom: self.h })?;
            let rt: ID2D1RenderTarget = self.rt.cast()?;
            rt.BeginDraw();
            rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
            let r = f(&rt);
            rt.EndDraw(None, None)?;
            r
        }
    }

    pub fn present(&self, x: i32, y: i32, alpha: u8) -> Result<()> {
        unsafe {
            UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&POINT { x, y }),
                Some(&SIZE { cx: self.w, cy: self.h }),
                Some(self.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    SourceConstantAlpha: alpha,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                    ..Default::default()
                }),
                ULW_ALPHA,
            )
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

pub fn brush(rt: &ID2D1RenderTarget, c: D2D1_COLOR_F) -> Result<ID2D1SolidColorBrush> {
    unsafe { rt.CreateSolidColorBrush(&c, None) }
}

pub fn register(class: PCWSTR, proc: WNDPROC) -> Result<HINSTANCE> {
    unsafe {
        let hi: HINSTANCE = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: proc,
            hInstance: hi,
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            style: CS_DBLCLKS,
            ..Default::default()
        });
        Ok(hi)
    }
}

impl Gfx {
    /// Windows' own symbol font (battery, network, search and so on).
    pub fn icon_font(&self, size: f32) -> Result<IDWriteTextFormat> {
        unsafe {
            self.dw.CreateTextFormat(
                w!("Segoe Fluent Icons"),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-us"),
            )
        }
    }
}

#[derive(Clone, Copy)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// One line of text, centred vertically in `r`.
pub fn text(rt: &ID2D1RenderTarget, f: &IDWriteTextFormat, s: &str, r: D2D_RECT_F, b: &ID2D1SolidColorBrush, a: Align) {
    if s.is_empty() {
        return;
    }
    let t: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        let _ = f.SetTextAlignment(match a {
            Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
            Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
        });
        rt.DrawText(&t, f, &r, b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
    }
}

pub fn text_width(g: &Gfx, f: &IDWriteTextFormat, s: &str) -> Result<f32> {
    let t: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        let l = g.dw.CreateTextLayout(&t, f, 4000.0, 200.0)?;
        let mut m = DWRITE_TEXT_METRICS::default();
        l.GetMetrics(&mut m)?;
        Ok(m.widthIncludingTrailingWhitespace)
    }
}

/// The dark outline and bright inner highlight that make a panel read as a piece of glass.
pub fn panel_edge(rt: &ID2D1RenderTarget, w: f32, h: f32, r: f32, light: bool) -> Result<()> {
    let round = |i: f32| D2D1_ROUNDED_RECT { rect: rect(i, i, w - i, h - i), radiusX: r - i, radiusY: r - i };
    unsafe {
        let dark = brush(rt, rgba(0.0, 0.0, 0.0, if light { 0.16 } else { 0.45 }))?;
        rt.DrawRoundedRectangle(&round(0.5), &dark, 1.0, None);
        let shine = |a: f32, p: f32| D2D1_GRADIENT_STOP { position: p, color: rgba(1.0, 1.0, 1.0, a) };
        let k = if light { 1.0 } else { 0.5 };
        let stops = rt.CreateGradientStopCollection(
            &[shine(0.85 * k, 0.0), shine(0.18 * k, 0.5), shine(0.45 * k, 1.0)],
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        )?;
        let b = rt.CreateLinearGradientBrush(
            &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: windows_numerics::Vector2 { X: 0.0, Y: 0.0 },
                endPoint: windows_numerics::Vector2 { X: w * 0.15, Y: h },
            },
            None,
            &stops,
        )?;
        rt.DrawRoundedRectangle(&round(1.5), &b, 1.0, None);
    }
    Ok(())
}
