//! Live system facts: theme, battery, CPU, memory, network, volume and clock.
use crate::win::wide;
use std::cell::Cell;
use windows::{
    Win32::{
        Foundation::*,
        Globalization::*,
        Media::Audio::{Endpoints::IAudioEndpointVolume, *},
        NetworkManagement::IpHelper::*,
        Storage::FileSystem::*,
        System::{Com::*, IO::DeviceIoControl, Power::*, Registry::*, SystemInformation::*, Threading::GetSystemTimes},
        UI::WindowsAndMessaging::*,
    },
    core::*,
};

pub fn reg_dword(path: PCWSTR, name: PCWSTR) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, path, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as *mut _), Some(&mut n))
    };
    r.is_ok().then_some(v)
}

const PERSONALIZE: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");

pub fn light(theme: &str) -> bool {
    match theme {
        "light" => true,
        "dark" => false,
        _ => reg_dword(PERSONALIZE, w!("SystemUsesLightTheme")).unwrap_or(1) != 0,
    }
}
pub fn transparency() -> bool {
    reg_dword(PERSONALIZE, w!("EnableTransparency")).unwrap_or(1) != 0
}

/// Switches Windows and all programs that follow it between dark and light.
pub fn set_dark(on: bool) {
    let v = !on as u32;
    for name in [w!("AppsUseLightTheme"), w!("SystemUsesLightTheme")] {
        let _ = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, PERSONALIZE, name, REG_DWORD.0, Some(&v as *const _ as *const _), 4) };
    }
    // Programs look again when told so. A program that hangs must not hold us up, hence the thread.
    std::thread::spawn(|| unsafe {
        let what = w!("ImmersiveColorSet");
        SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(what.as_ptr() as isize), SMTO_ABORTIFHUNG, 200, None);
    });
}

/// Asks the built-in screen something. Fails when there is none, such as with only an external monitor.
fn lcd(code: u32, send: &[u8], back: &mut [u8]) -> Result<u32> {
    unsafe {
        let h = Owned::new(CreateFileW(w!("\\\\.\\LCD"), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None)?);
        let mut n = 0;
        DeviceIoControl(*h, code, Some(send.as_ptr() as *const _), send.len() as u32, Some(back.as_mut_ptr() as *mut _), back.len() as u32, Some(&mut n), None)?;
        Ok(n)
    }
}
/// Brightness of the built-in screen in percent.
pub fn brightness() -> Option<u32> {
    let mut b = [0u8; 3]; // which value is in use (1 = charger), the one for the charger, the one for the battery
    let n = lcd(0x230498, &[], &mut b).ok()?;
    (n == 3).then_some(if b[0] == 1 { b[1] } else { b[2] }.min(100) as u32)
}
pub fn set_brightness(p: u32) {
    let p = p.min(100) as u8;
    let _ = lcd(0x23049C, &[3, p, p], &mut []); // 3 = on the charger and on the battery
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Battery {
    pub present: bool,
    pub pct: u8,
    pub plugged: bool,
    pub charging: bool,
}

pub fn battery() -> Battery {
    let mut s = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut s) }.is_err() {
        return Battery::default();
    }
    Battery {
        present: s.BatteryFlag & 128 == 0 && s.BatteryLifePercent <= 100,
        pct: s.BatteryLifePercent.min(100),
        plugged: s.ACLineStatus == 1,
        charging: s.BatteryFlag != 255 && s.BatteryFlag & 8 != 0,
    }
}

#[derive(Default)]
pub struct Cpu(Cell<(u64, u64)>);

impl Cpu {
    /// Percent of the whole processor used since the last call.
    pub fn read(&self) -> u32 {
        let f = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
        let (mut i, mut k, mut u) = Default::default();
        if unsafe { GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)) }.is_err() {
            return 0;
        }
        let (idle, total) = (f(i), f(k) + f(u)); // kernel time already includes idle time
        let (pi, pt) = self.0.replace((idle, total));
        let (di, dt) = (idle.saturating_sub(pi), total.saturating_sub(pt));
        if dt == 0 { 0 } else { (100 * dt.saturating_sub(di) / dt) as u32 }
    }
}

/// (percent used, used GB, total GB)
pub fn memory() -> (u32, f32, f32) {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    if unsafe { GlobalMemoryStatusEx(&mut m) }.is_err() {
        return (0, 0.0, 0.0);
    }
    let gb = |b: u64| b as f32 / 1073741824.0;
    (m.dwMemoryLoad, gb(m.ullTotalPhys - m.ullAvailPhys), gb(m.ullTotalPhys))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Net {
    Off,
    Wifi,
    Wired,
}

pub fn net() -> Net {
    unsafe {
        let mut idx = 0u32;
        // Asks the routing table only. Nothing is sent to this address.
        if GetBestInterface(u32::from_ne_bytes([1, 1, 1, 1]), &mut idx) != 0 {
            return Net::Off;
        }
        let mut row = MIB_IF_ROW2 { InterfaceIndex: idx, ..Default::default() };
        if GetIfEntry2(&mut row).is_err() {
            return Net::Off;
        }
        if row.Type == 71 { Net::Wifi } else { Net::Wired }
    }
}

fn endpoint() -> Result<IAudioEndpointVolume> {
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        e.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)
    }
}

/// (percent, muted). None when there is no sound device.
pub fn volume() -> Option<(u32, bool)> {
    unsafe {
        let v = endpoint().ok()?;
        Some(((v.GetMasterVolumeLevelScalar().ok()? * 100.0).round() as u32, v.GetMute().ok()?.as_bool()))
    }
}
pub fn change_volume(step: i32) {
    if let (Ok(v), Some((now, _))) = (endpoint(), volume()) {
        let _ = unsafe { v.SetMasterVolumeLevelScalar((now as i32 + step).clamp(0, 100) as f32 / 100.0, std::ptr::null()) };
    }
}
/// Sets the volume, and turns the sound back on if it was muted.
pub fn set_volume(p: u32) {
    if let Ok(v) = endpoint() {
        unsafe {
            let _ = v.SetMasterVolumeLevelScalar(p.min(100) as f32 / 100.0, std::ptr::null());
            if p > 0 {
                let _ = v.SetMute(false, std::ptr::null());
            }
        }
    }
}
pub fn toggle_mute() {
    if let (Ok(v), Some((_, m))) = (endpoint(), volume()) {
        let _ = unsafe { v.SetMute(!m, std::ptr::null()) };
    }
}

pub fn clock(date: &str, time: &str) -> String {
    let (mut d, mut t) = ([0u16; 80], [0u16; 80]);
    let (dn, tn) = unsafe {
        (
            GetDateFormatEx(PCWSTR::null(), ENUM_DATE_FORMATS_FLAGS(0), None, PCWSTR(wide(date).as_ptr()), Some(&mut d), PCWSTR::null()),
            GetTimeFormatEx(PCWSTR::null(), TIME_FORMAT_FLAGS(0), None, PCWSTR(wide(time).as_ptr()), Some(&mut t)),
        )
    };
    let s = |b: &[u16], n: i32| String::from_utf16_lossy(&b[..(n.max(1) - 1) as usize]);
    format!("{}  {}", s(&d, dn), s(&t, tn)).trim().to_string()
}

