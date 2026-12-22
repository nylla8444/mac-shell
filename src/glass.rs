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
        UI::WindowsAndMessaging::*,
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
            target.SetRoot(&root)?;
            Ok(Self { hwnd, _target: target, root, blur, tint, tint_brush, geo })
        }
    }

    pub fn set_tint(&self, a: u8, r: u8, g: u8, b: u8) -> Result<()> {
        self.tint_brush.SetColor(Color { A: a, R: r, G: g, B: b })
    }

    pub fn place(&self, x: i32, y: i32, w: i32, h: i32, radius: f32) -> Result<()> {
        let size = Vector2 { X: w as f32, Y: h as f32 };
        self.root.SetSize(size)?;
        self.root.SetOffset(Vector3 { X: 0.0, Y: 0.0, Z: 0.0 })?;
        self.blur.SetSize(size)?;
        self.tint.SetSize(size)?;
        self.geo.SetSize(size)?;
        self.geo.SetCornerRadius(Vector2 { X: radius, Y: radius })?;
        unsafe {
            SetWindowPos(self.hwnd, None, x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER)
        }
    }

    /// Moves only the visible piece of glass inside its window.
    pub fn shape(&self, x: f32, y: f32, w: f32, h: f32, radius: f32) -> Result<()> {
        self.geo.SetOffset(Vector2 { X: x, Y: y })?;
        self.geo.SetSize(Vector2 { X: w, Y: h })?;
        self.geo.SetCornerRadius(Vector2 { X: radius, Y: radius })
    }

    pub fn show(&self, on: bool) {
        unsafe {
            let _ = ShowWindow(self.hwnd, if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
    }

    pub fn opacity(&self, o: f32) {
        let _ = self.root.SetOpacity(o);
    }
}

