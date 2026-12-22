//! The blurred "glass" behind our panels. The blur is done by Windows' own compositor (DWM),
//! clipped to an antialiased rounded rectangle, so this process needs no graphics device.
use crate::gfx::register;
use windows::{
    System::DispatcherQueueController,
    UI::{
        Color,
        Composition::{Desktop::DesktopWindowTarget, *},
    },
    Win32::{
        Foundation::*,
        Graphics::Dwm::*,
        System::WinRT::{Composition::ICompositorDesktopInterop, *},
        UI::{HiDpi::GetDpiForSystem, WindowsAndMessaging::*},
    },
    core::*,
};
use windows_numerics::{Vector2, Vector3};

/// Must be created once per thread, before any `Glass`.
pub struct Compose {
    pub comp: Compositor,
    _queue: DispatcherQueueController,
}

impl Compose {
    pub fn new() -> Result<Self> {
        unsafe {
            let q = CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?;
            Ok(Self { comp: Compositor::new()?, _queue: q })
        }
    }
}

pub struct Glass {
    pub hwnd: HWND,
    _target: DesktopWindowTarget,
    base: ContainerVisual,
    shade: LayerVisual,
    shape: ShapeVisual,
    shape_geo: CompositionRoundedRectangleGeometry,
    margin: f32, // room around the glass for its shadow
    root: ContainerVisual,
    blur: SpriteVisual,
    tint: SpriteVisual,
    tint_brush: CompositionColorBrush,
    geo: CompositionRoundedRectangleGeometry,
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        _ => unsafe { DefWindowProcW(h, m, w, l) },
    }
}

impl Glass {
    pub fn new(c: &Compose) -> Result<Self> {
        unsafe {
            let class = w!("MacShellGlass");
            let hi = register(class, Some(proc))?;
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST,
                class,
                w!("mac-shell glass"),
                WS_POPUP,
                0,
                0,
                10,
                10,
                None,
                None,
                Some(hi),
                None,
            )?;
            let on = BOOL(1);
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_HOSTBACKDROPBRUSH,
                &on as *const _ as *const _,
                size_of::<BOOL>() as u32,
            )?;
            let interop: ICompositorDesktopInterop = c.comp.cast()?;
            let target = interop.CreateDesktopWindowTarget(hwnd, true)?;
            let root = c.comp.CreateContainerVisual()?;
            let blur = c.comp.CreateSpriteVisual()?;
            blur.SetBrush(&c.comp.CreateHostBackdropBrush()?)?;
            let tint_brush = c.comp.CreateColorBrush()?;
            let tint = c.comp.CreateSpriteVisual()?;
            tint.SetBrush(&tint_brush)?;
            root.Children()?.InsertAtTop(&blur)?;
            root.Children()?.InsertAtTop(&tint)?;
            let geo = c.comp.CreateRoundedRectangleGeometry()?;
            root.SetClip(&c.comp.CreateGeometricClipWithGeometry(&geo)?)?;
            // A soft shadow below the glass. The blurred picture is opaque, so the shadow only shows around it.
            let k = GetDpiForSystem() as f32 / 96.0;
            let shape = c.comp.CreateShapeVisual()?;
            let shape_geo = c.comp.CreateRoundedRectangleGeometry()?;
            let fill = c.comp.CreateSpriteShapeWithGeometry(&shape_geo)?;
            // The shadow is as strong as the shape is solid. Its own opacity setting changed nothing in tests.
            fill.SetFillBrush(&c.comp.CreateColorBrushWithColor(Color { A: 72, R: 0, G: 0, B: 0 })?)?;
            shape.Shapes()?.Append(&fill)?;
            let shadow = c.comp.CreateDropShadow()?;
            shadow.SetBlurRadius(30.0 * k)?;
            shadow.SetOffset(Vector3 { X: 0.0, Y: 7.0 * k, Z: 0.0 })?;
            shadow.SetSourcePolicy(CompositionDropShadowSourcePolicy::InheritFromVisualContent)?;
            let shade = c.comp.CreateLayerVisual()?;
            shade.SetShadow(&shadow)?;
            shade.Children()?.InsertAtTop(&shape)?;
            let base = c.comp.CreateContainerVisual()?;
            base.Children()?.InsertAtTop(&shade)?;
            base.Children()?.InsertAtTop(&root)?;
            target.SetRoot(&base)?;
            Ok(Self { hwnd, _target: target, base, shade, shape, shape_geo, margin: (36.0 * k).round(), root, blur, tint, tint_brush, geo })
        }
    }

    pub fn set_tint(&self, a: u8, r: u8, g: u8, b: u8) -> Result<()> {
        self.tint_brush.SetColor(Color { A: a, R: r, G: g, B: b })
    }

    /// Puts the glass at this spot on the screen. The window is larger, to leave room for the shadow.
    pub fn place(&self, x: i32, y: i32, w: i32, h: i32, radius: f32) -> Result<()> {
        let m = self.margin as i32;
        let size = Vector2 { X: (w + 2 * m) as f32, Y: (h + 2 * m) as f32 };
        self.base.SetSize(size)?;
        self.root.SetSize(size)?;
        self.blur.SetSize(size)?;
        self.tint.SetSize(size)?;
        self.shape(0.0, 0.0, w as f32, h as f32, radius)?;
        unsafe {
            SetWindowPos(self.hwnd, None, x - m, y - m, w + 2 * m, h + 2 * m, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER)
        }
    }

    /// Changes only the visible piece of glass, measured from where `place` put it.
    pub fn shape(&self, x: f32, y: f32, w: f32, h: f32, radius: f32) -> Result<()> {
        // The shadow is cast by a layer of its own, one pixel smaller so its edge never shows.
        // The layer itself has to move: Windows draws it in the wrong place when only its content moves.
        let (inner, r) = (Vector2 { X: w - 2.0, Y: h - 2.0 }, (radius - 1.0).max(0.0));
        self.shade.SetOffset(Vector3 { X: x + self.margin + 1.0, Y: y + self.margin + 1.0, Z: 0.0 })?;
        self.shade.SetSize(inner)?;
        self.shape.SetSize(inner)?;
        self.shape_geo.SetSize(inner)?;
        self.shape_geo.SetCornerRadius(Vector2 { X: r, Y: r })?;
        self.geo.SetOffset(Vector2 { X: x + self.margin, Y: y + self.margin })?;
        self.geo.SetSize(Vector2 { X: w, Y: h })?;
        self.geo.SetCornerRadius(Vector2 { X: radius, Y: radius })
    }

    pub fn show(&self, on: bool) {
        unsafe {
            let _ = ShowWindow(self.hwnd, if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
    }
}