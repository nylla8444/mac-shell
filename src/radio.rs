//! Wi-Fi and Bluetooth switches. Windows can take seconds to answer, so every call runs on a thread of its own
//! and the answer comes back to the main window as a message.
use windows::{
    Devices::Radios::*,
    Networking::Connectivity::*,
    Win32::{
        Foundation::*,
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
        UI::WindowsAndMessaging::PostMessageW,
    },
    core::*,
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Wifi,
    Bluetooth,
}

/// `None` means this computer has no such radio, or Windows does not let programs switch it.
#[derive(Clone, PartialEq, Default, Debug)]
pub struct Radios {
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    pub network: String, // name of the Wi-Fi network in use
}

fn kind(k: Kind) -> RadioKind {
    match k {
        Kind::Wifi => RadioKind::WiFi,
        Kind::Bluetooth => RadioKind::Bluetooth,
    }
}

fn read(change: Option<(Kind, bool)>) -> Result<Radios> {
    let mut r = Radios::default();
    if Radio::RequestAccessAsync()?.join()? != RadioAccessStatus::Allowed {
        return Ok(r);
    }
    for radio in Radio::GetRadiosAsync()?.join()? {
        let k = radio.Kind()?;
        if let Some((_, on)) = change.filter(|c| kind(c.0) == k) {
            let _ = radio.SetStateAsync(if on { RadioState::On } else { RadioState::Off })?.join();
        }
        let on = Some(radio.State()? == RadioState::On);
        match k {
            RadioKind::WiFi => r.wifi = r.wifi.max(on),
            RadioKind::Bluetooth => r.bluetooth = r.bluetooth.max(on),
            _ => {}
        }
    }
    if r.wifi == Some(true) {
        for p in NetworkInformation::GetConnectionProfiles()? {
            if p.IsWlanConnectionProfile()? && p.GetNetworkConnectivityLevel()? != NetworkConnectivityLevel::None {
                r.network = p.ProfileName()?.to_string();
            }
        }
    }
    Ok(r)
}

/// Switches a radio if asked to, then sends the state of both to `main`. `ask` comes back with the answer.
pub fn ask(main: HWND, ask: usize, change: Option<(Kind, bool)>) {
    let main = main.0 as isize;
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let p = Box::into_raw(Box::new(read(change).unwrap_or_default()));
        if PostMessageW(Some(HWND(main as *mut _)), crate::RADIOS, WPARAM(ask), LPARAM(p as isize)).is_err() {
            drop(Box::from_raw(p));
        }
        CoUninitialize();
    });
}
