//! State shared by every part, plus the look that keeps them consistent.
use crate::{
    apps::{self, Catalog, Entry},
    bar::Bar,
    center::Center,
    cfg::Cfg,
    control::Control,
    dock::Dock,
    gfx::*,
    glass::{Compose, Glass},
    menu::Menu,
    search::Search,
    sys,
};
use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
    sync::atomic::{AtomicPtr, Ordering},
};
use windows::{
    Win32::{Foundation::*, Graphics::Direct2D::Common::D2D1_COLOR_F},
    core::*,
};

pub struct App {
    pub gfx: Gfx,
    pub compose: Compose,
    pub cfg: RefCell<Rc<Cfg>>,
    pub scale: f32,
    pub sw: i32,
    pub sh: i32,
    pub main: HWND,
    pub active: Cell<HWND>, // last window that is not ours
    pub catalog: RefCell<Rc<Catalog>>,
    pub cpu: sys::Cpu,
    pub look: Cell<(bool, bool)>, // light mode and transparency effects, to notice changes
    pub power_drops: Cell<u32>, // times the charger cut out since start
    pub menu: OnceCell<Rc<Menu>>,
    pub bar: OnceCell<Rc<Bar>>,
    pub dock: OnceCell<Rc<Dock>>,
    pub search: OnceCell<Rc<Search>>,
    pub control: OnceCell<Rc<Control>>, // made when it is first opened
    pub center: OnceCell<Rc<Center>>,   // the same
}

static APP: AtomicPtr<App> = AtomicPtr::new(std::ptr::null_mut());

/// The one App. It is created before any window handles messages and lives until the process ends.
pub fn app() -> &'static App {
    unsafe { &*APP.load(Ordering::Relaxed) }
}
pub fn ready() -> bool {
    !APP.load(Ordering::Relaxed).is_null()
}
pub fn install(a: App) -> &'static App {
    APP.store(Box::into_raw(Box::new(a)), Ordering::Relaxed);
    app()
}

impl App {
    pub fn cfg(&self) -> Rc<Cfg> {
        self.cfg.borrow().clone()
    }
    pub fn menu(&self) -> &Rc<Menu> {
        self.menu.get().expect("menu is created at startup")
    }
    /// Something that belongs to the menu bar is open: a menu, Control Center or Notification Center.
    pub fn bar_busy(&self) -> bool {
        self.menu().open.get() || self.control.get().is_some_and(|c| c.open.get()) || self.center.get().is_some_and(|c| c.open.get())
    }
    pub fn light(&self) -> bool {
        sys::light(&self.cfg().s("look.theme", "auto"))
    }
    /// Text colour on glass.
    pub fn ink(&self, a: f32) -> D2D1_COLOR_F {
        Self::ink_on(self.light(), a)
    }
    pub fn ink_on(light: bool, a: f32) -> D2D1_COLOR_F {
        if light { rgba(0.0, 0.0, 0.0, 0.88 * a) } else { rgba(1.0, 1.0, 1.0, 0.94 * a) }
    }
    pub fn corner(&self) -> f32 {
        self.cfg().n("look.corner", 20.0, 0.0, 40.0) * self.scale
    }
    pub fn tint(&self, g: &Glass, strength: f32) -> Result<()> {
        let k = self.cfg().n("look.glass", 0.35, 0.0, 1.0);
        // With transparency effects off there is no blur to look through, so use a solid panel.
        let a = if sys::transparency() { ((60.0 + 170.0 * k) * strength).min(255.0) as u8 } else { 250 };
        if self.light() { g.set_tint(a, 246, 246, 250) } else { g.set_tint(a, 30, 30, 34) }
    }
    pub fn entry(&self, h: HWND) -> Option<Entry> {
        self.catalog.borrow().of_window(h)
    }
    pub fn note_active(&self, h: HWND) {
        if apps::is_app_window(h) {
            self.active.set(h);
            crate::switcher::used(h);
        }
    }
}


