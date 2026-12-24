//! The blurred "glass" behind our panels. The blur is done by Windows' own compositor (DWM),
//! clipped to an antialiased rounded rectangle, so this process needs no graphics device.
use crate::gfx::register;
use std::cell::{Cell, RefCell};
use windows::{
    System::DispatcherQueueController,
    UI::{
        Color,
        Composition::{Desktop::DesktopWindowTarget, *},
    },
    Win32::{
        Foundation::*,
        Graphics::{Direct2D::Common::D2D_RECT_F, Dwm::*},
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
    comp: Compositor,
    _target: DesktopWindowTarget,
    base: ContainerVisual,
    margin: f32, // room around the glass for its shadow
    tint_brush: CompositionColorBrush,
    panes: RefCell<Vec<Pane>>, // later ones lie on top. Most windows have just one
    at: Cell<(i32, i32)>,
}

/// One rounded piece of glass with its shadow.
struct Pane {
    base: ContainerVisual,
    shade: LayerVisual,
    shape: ShapeVisual,
    shape_geo: CompositionRoundedRectangleGeometry,
    root: ContainerVisual,
    blur: SpriteVisual,
    tint: SpriteVisual,
    geo: CompositionRoundedRectangleGeometry,
}

impl Pane {
    fn new(c: &Compositor, tint_brush: &CompositionColorBrush) -> Result<Self> {
        let root = c.CreateContainerVisual()?;
        let blur = c.CreateSpriteVisual()?;
        blur.SetBrush(&c.CreateHostBackdropBrush()?)?;
        let tint = c.CreateSpriteVisual()?;
        tint.SetBrush(tint_brush)?;
        root.Children()?.InsertAtTop(&blur)?;
        root.Children()?.InsertAtTop(&tint)?;
        let geo = c.CreateRoundedRectangleGeometry()?;
        root.SetClip(&c.CreateGeometricClipWithGeometry(&geo)?)?;
        // A soft shadow below the glass. The blurred picture is opaque, so the shadow only shows around it.
        let k = unsafe { GetDpiForSystem() } as f32 / 96.0;
        let shape = c.CreateShapeVisual()?;
        let shape_geo = c.CreateRoundedRectangleGeometry()?;
        let fill = c.CreateSpriteShapeWithGeometry(&shape_geo)?;
        // The shadow is as strong as the shape is solid. Its own opacity setting changed nothing in tests.
        fill.SetFillBrush(&c.CreateColorBrushWithColor(Color { A: 72, R: 0, G: 0, B: 0 })?)?;
        shape.Shapes()?.Append(&fill)?;
        let shadow = c.CreateDropShadow()?;
        shadow.SetBlurRadius(30.0 * k)?;
        shadow.SetOffset(Vector3 { X: 0.0, Y: 7.0 * k, Z: 0.0 })?;
        shadow.SetSourcePolicy(CompositionDropShadowSourcePolicy::InheritFromVisualContent)?;
        let shade = c.CreateLayerVisual()?;
        shade.SetShadow(&shadow)?;
        shade.Children()?.InsertAtTop(&shape)?;
        let base = c.CreateContainerVisual()?;
        base.Children()?.InsertAtTop(&shade)?;
        base.Children()?.InsertAtTop(&root)?;
        Ok(Self { base, shade, shape, shape_geo, root, blur, tint, geo })
    }

    /// `x` and `y` are inside the window, `all` is the size of the window.
    fn put(&self, x: f32, y: f32, w: f32, h: f32, radius: f32, all: Vector2) -> Result<()> {
        for v in [self.base.cast::<Visual>()?, self.root.cast()?, self.blur.cast()?, self.tint.cast()?] {
            v.SetSize(all)?;
        }
        // The shadow is cast by a layer of its own, one pixel smaller so its edge never shows.
        // The layer itself has to move: Windows draws it in the wrong place when only its content moves.
        let (inner, r) = (Vector2 { X: w - 2.0, Y: h - 2.0 }, (radius - 1.0).max(0.0));
        self.shade.SetOffset(Vector3 { X: x + 1.0, Y: y + 1.0, Z: 0.0 })?;
        self.shade.SetSize(inner)?;
        self.shape.SetSize(inner)?;
        self.shape_geo.SetSize(inner)?;
        self.shape_geo.SetCornerRadius(Vector2 { X: r, Y: r })?;
        self.geo.SetOffset(Vector2 { X: x, Y: y })?;
        self.geo.SetSize(Vector2 { X: w, Y: h })?;
        self.geo.SetCornerRadius(Vector2 { X: radius, Y: radius })
    }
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
            let base = c.comp.CreateContainerVisual()?;
            target.SetRoot(&base)?;
            let tint_brush = c.comp.CreateColorBrush()?;
            let margin = (36.0 * GetDpiForSystem() as f32 / 96.0).round();
            let g = Self { hwnd, comp: c.comp.clone(), _target: target, base, margin, tint_brush, panes: Default::default(), at: Default::default() };
            g.need(1)?;
            Ok(g)
        }
    }

    /// Makes sure there are this many panes, and shows only those.
    fn need(&self, n: usize) -> Result<()> {
        let mut p = self.panes.borrow_mut();
        while p.len() < n {
            let one = Pane::new(&self.comp, &self.tint_brush)?;
            self.base.Children()?.InsertAtTop(&one.base)?;
            p.push(one);
        }
        for (i, p) in p.iter().enumerate() {
            p.base.SetIsVisible(i < n)?;
        }
        Ok(())
    }

    pub fn set_tint(&self, a: u8, r: u8, g: u8, b: u8) -> Result<()> {
        self.tint_brush.SetColor(Color { A: a, R: r, G: g, B: b })
    }

    /// Puts the glass at this spot on the screen. The window is larger, to leave room for the shadow.
    pub fn place(&self, x: i32, y: i32, w: i32, h: i32, radius: f32) -> Result<()> {
        let m = self.margin as i32;
        self.base.SetSize(Vector2 { X: (w + 2 * m) as f32, Y: (h + 2 * m) as f32 })?;
        self.at.set((x, y));
        self.shape(0.0, 0.0, w as f32, h as f32, radius)?;
        unsafe {
            SetWindowPos(self.hwnd, None, x - m, y - m, w + 2 * m, h + 2 * m, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER)
        }
    }

    /// Moves everything to another spot on the screen.
    pub fn go(&self, x: i32, y: i32) -> Result<()> {
        if self.at.replace((x, y)) == (x, y) {
            return Ok(());
        }
        let m = self.margin as i32;
        unsafe { SetWindowPos(self.hwnd, None, x - m, y - m, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER) }
    }

    /// Changes only the visible piece of glass, measured from where `place` put it.
    pub fn shape(&self, x: f32, y: f32, w: f32, h: f32, radius: f32) -> Result<()> {
        self.panes.borrow()[0].put(x + self.margin, y + self.margin, w, h, radius, self.base.Size()?)
    }

    /// Shows several pieces with these places and corners. With `cut` nothing shows above or below the window's own area.
    pub fn panes(&self, all: &[(D2D_RECT_F, f32)], cut: bool) -> Result<()> {
        self.need(all.len())?;
        let (size, m) = (self.base.Size()?, self.margin);
        for (p, (r, radius)) in self.panes.borrow().iter().zip(all) {
            p.put(r.left + m, r.top + m, r.right - r.left, r.bottom - r.top, *radius, size)?;
        }
        let e = if cut { m } else { 0.0 };
        self.base.SetClip(&self.comp.CreateInsetClipWithInsets(0.0, e, 0.0, e)?)
    }

    pub fn show(&self, on: bool) {
        unsafe {
            let _ = ShowWindow(self.hwnd, if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
    }
}