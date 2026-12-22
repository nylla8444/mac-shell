mod gfx;
mod glass;

use gfx::*;
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Direct2D::*, Gdi::*},
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::*,
};

unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if m == WM_PAINT {
            // Test pattern: coloured stripes, so blur is easy to see and nothing private is captured.
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(h, &mut rc);
            let cols = [0x3a5cf0u32, 0x2fa8ff, 0x59c734, 0xff7a00, 0xd6563a, 0xaf52de];
            let mut x = 0;
            let mut i = 0;
            while x < rc.right {
                let b = CreateSolidBrush(COLORREF(cols[i % cols.len()]));
                FillRect(dc, &RECT { left: x, top: 0, right: x + 48, bottom: rc.bottom }, b);
                let _ = DeleteObject(b.into());
                x += 48;
                i += 1;
            }
            let _ = EndPaint(h, &ps);
            return LRESULT(0);
        }
        DefWindowProcW(h, m, w, l)
    }
}

fn demo() -> Result<()> {
    unsafe {
        let gfx = Gfx::new()?;
        let compose = glass::Compose::new()?;
        let hi = register(w!("MacShellTest"), Some(plain))?;
        let back = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("MacShellTest"),
            w!("mac-shell test backdrop"),
            WS_POPUP,
            300, 400, 1000, 300,
            None, None, Some(hi), None,
        )?;
        let _ = ShowWindow(back, SW_SHOWNOACTIVATE);
        let g = glass::Glass::new(&compose)?;
        g.set_tint(70, 245, 245, 250)?;
        g.place(400, 470, 800, 140, 40.0)?;
        g.show(true);
        let top = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("MacShellTest"),
            w!("mac-shell test content"),
            WS_POPUP,
            0, 0, 0, 0,
            None, None, Some(hi), None,
        )?;
        let s = Surface::new(&gfx, top, 800, 140)?;
        let f = gfx.font(30.0, 600)?;
        s.draw(|rt| {
            let edge = brush(rt, rgba(1.0, 1.0, 1.0, 0.55))?;
            rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: rect(1.0, 1.0, 799.0, 139.0), radiusX: 39.0, radiusY: 39.0 },
                &edge, 1.5, None,
            );
            let ink = brush(rt, rgba(0.05, 0.05, 0.08, 0.95))?;
            let t: Vec<u16> = "Glass test".encode_utf16().collect();
            rt.DrawText(&t, &f, &rect(40.0, 48.0, 760.0, 100.0), &ink, D2D1_DRAW_TEXT_OPTIONS_NONE, Default::default());
            Ok(())
        })?;
        s.present(400, 470, 255)?;
        let _ = ShowWindow(top, SW_SHOWNOACTIVATE);
        SetTimer(Some(top), 1, 8000, None);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            if m.message == WM_TIMER && m.hwnd == top {
                break;
            }
            DispatchMessageW(&m);
        }
        Ok(())
    }
}

fn main() -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    demo()
}
