//! Installed apps, open windows and icons, all read through documented Windows calls.
use crate::win::wide;
use std::{collections::HashMap, ffi::c_void};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        Storage::{EnhancedStorage::*, Packaging::Appx::GetApplicationUserModelId},
        System::{Com::*, Threading::*},
        UI::{
            Shell::{PropertiesSystem::*, *},
            WindowsAndMessaging::*,
        },
    },
    core::*,
};

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub id: String,     // what Windows calls the app (AppUserModelID)
    pub target: String, // program path in lower case, empty for Store apps
}

#[derive(Default)]
pub struct Catalog {
    pub list: Vec<Entry>,
    by_id: HashMap<String, usize>,
    by_exe: HashMap<String, usize>,
}

unsafe fn take(p: PWSTR) -> String {
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const c_void));
        s
    }
}

impl Catalog {
    /// Reads the same list the Start menu shows. Slow (disk), so call it from a worker thread.
    pub fn read() -> Result<Self> {
        let mut c = Self::default();
        unsafe {
            let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
            let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
            loop {
                let mut one = [None];
                let mut n = 0;
                if items.Next(&mut one, Some(&mut n)).is_err() || n == 0 {
                    break;
                }
                let Some(it) = one[0].take() else { break };
                let (Ok(name), Ok(id)) = (it.GetDisplayName(SIGDN_NORMALDISPLAY), it.GetDisplayName(SIGDN_PARENTRELATIVEPARSING)) else {
                    continue;
                };
                let (name, id) = (take(name), take(id));
                let target = it
                    .cast::<IShellItem2>()
                    .and_then(|i| i.GetString(&PKEY_Link_TargetParsingPath))
                    .map(|p| take(p).to_lowercase())
                    .unwrap_or_default();
                c.add(Entry { name, id, target });
            }
        }
        c.list.sort_by_key(|e| e.name.to_lowercase());
        c.index();
        Ok(c)
    }

    fn add(&mut self, e: Entry) {
        self.list.push(e);
    }

    fn index(&mut self) {
        for (i, e) in self.list.iter().enumerate() {
            self.by_id.entry(e.id.to_lowercase()).or_insert(i);
            if e.target.ends_with(".exe") {
                self.by_exe.entry(e.target.clone()).or_insert(i);
            }
        }
    }

    pub fn by_id(&self, id: &str) -> Option<&Entry> {
        self.by_id.get(&id.to_lowercase()).map(|&i| &self.list[i])
    }

    /// Finds the app a window belongs to. Apps that are not in the Start menu are named after their file.
    pub fn of_window(&self, h: HWND) -> Option<Entry> {
        let (id, exe) = identity(h);
        if let Some(e) = id.as_deref().and_then(|i| self.by_id(i)) {
            return Some(e.clone());
        }
        let exe = exe?;
        if let Some(&i) = self.by_exe.get(&exe.to_lowercase()) {
            return Some(self.list[i].clone());
        }
        let stem = std::path::Path::new(&exe).file_stem()?.to_string_lossy().to_string();
        Some(Entry { name: stem, id: exe.clone(), target: exe.to_lowercase() })
    }
}

fn identity(h: HWND) -> (Option<String>, Option<String>) {
    unsafe {
        let mut id = SHGetPropertyStoreForWindow::<IPropertyStore>(h)
            .and_then(|s| s.GetValue(&PKEY_AppUserModel_ID))
            .ok()
            .map(|v| v.to_string())
            .filter(|s| !s.is_empty());
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return (id, None);
        };
        if id.is_none() {
            let mut b = [0u16; 256];
            let mut n = b.len() as u32;
            if GetApplicationUserModelId(p, &mut n, Some(PWSTR(b.as_mut_ptr()))).is_ok() && n > 1 {
                id = Some(String::from_utf16_lossy(&b[..n as usize - 1]));
            }
        }
        let mut b = [0u16; 1024];
        let mut n = b.len() as u32;
        let exe = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n)
            .is_ok()
            .then(|| String::from_utf16_lossy(&b[..n as usize]));
        let _ = CloseHandle(p);
        (id, exe)
    }
}

/// True for windows that Alt+Tab would show.
pub fn is_app_window(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() || GetWindowTextLengthW(h) == 0 {
            return false;
        }
        let ex = WINDOW_EX_STYLE(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32);
        if ex.contains(WS_EX_TOOLWINDOW) || ex.contains(WS_EX_NOACTIVATE) {
            return false;
        }
        if !ex.contains(WS_EX_APPWINDOW) && GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid()) {
            return false;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4);
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        cloaked == 0 && pid != GetCurrentProcessId()
    }
}

pub fn windows() -> Vec<HWND> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        if is_app_window(h) {
            unsafe { (*(l.0 as *mut Vec<HWND>)).push(h) };
        }
        true.into()
    }
    let mut v: Vec<HWND> = vec![];
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut v as *mut _ as isize)) };
    v
}

pub fn activate(h: HWND) {
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindowAsync(h, SW_RESTORE);
        }
        let _ = SetForegroundWindow(h);
    }
}

/// Opens an app by its id, or a file, folder, settings page or web address.
pub fn open(what: &str) {
    let path = if what.contains('!') || (!what.contains(':') && !what.contains('\\')) || what.starts_with('{') {
        format!("shell:AppsFolder\\{what}")
    } else {
        what.to_string()
    };
    unsafe {
        ShellExecuteW(None, w!("open"), PCWSTR(wide(&path).as_ptr()), None, None, SW_SHOWNORMAL);
    }
}

/// Square icon pixels, premultiplied BGRA.
#[derive(Clone)]
pub struct Pixels {
    pub size: u32,
    pub data: Vec<u8>,
}

pub fn icon(id: &str, px: i32) -> Option<Pixels> {
    unsafe {
        let direct = id.contains(":\\") || id.starts_with("shell:") || id.starts_with("::");
        let path = if direct { id.to_string() } else { format!("shell:AppsFolder\\{id}") };
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(PCWSTR(wide(&path).as_ptr()), None).ok()?;
        let bmp = f.GetImage(SIZE { cx: px, cy: px }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK).ok()?;
        let r = pixels(bmp);
        let _ = DeleteObject(bmp.into());
        r
    }
}

unsafe fn pixels(bmp: HBITMAP) -> Option<Pixels> {
    unsafe {
        let mut b = BITMAP::default();
        if GetObjectW(bmp.into(), size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as *mut _)) == 0 || b.bmWidth != b.bmHeight {
            return None;
        }
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: b.bmWidth,
                biHeight: -b.bmHeight,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut data = vec![0u8; (b.bmWidth * b.bmHeight * 4) as usize];
        let dc = CreateCompatibleDC(None);
        let ok = GetDIBits(dc, bmp, 0, b.bmHeight as u32, Some(data.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        if ok == 0 {
            return None;
        }
        if data.chunks_exact(4).all(|p| p[3] == 0) {
            data.chunks_exact_mut(4).for_each(|p| p[3] = 255); // icon without transparency
        } else {
            for p in data.chunks_exact_mut(4) {
                let a = p[3];
                p[..3].iter_mut().for_each(|c| *c = (*c).min(a)); // keep it valid for blending
            }
        }
        Some(Pixels { size: b.bmWidth as u32, data })
    }
}

/// Starts a program by file name, with optional arguments.
pub fn run(exe: &str, args: &str) {
    unsafe {
        ShellExecuteW(None, w!("open"), PCWSTR(wide(exe).as_ptr()), PCWSTR(wide(args).as_ptr()), None, SW_SHOWNORMAL);
    }
}
