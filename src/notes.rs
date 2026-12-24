//! Reads Windows' list of notifications, and removes the ones the user clears. Nothing is stored or sent anywhere.
//! Windows may take a moment to answer, so every call runs on a thread of its own and answers with a message.
use crate::cfg;
use std::fs;
use windows::{
    UI::Notifications::{Management::*, *},
    Win32::{
        Foundation::*,
        System::{
            Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
            SystemInformation::GetSystemTimeAsFileTime,
        },
        UI::WindowsAndMessaging::PostMessageW,
    },
    core::*,
};

#[derive(Clone, PartialEq, Default)]
pub struct Note {
    pub id: u32,
    pub app: String,  // what Windows calls the app
    pub name: String, // what people call it
    pub title: String,
    pub body: String,
    pub time: i64, // in seconds, see now()
}

/// `None` when Windows does not let programs read notifications.
pub type Answer = (usize, Option<Vec<Note>>);

/// Seconds since the year 1601, the way Windows counts.
pub fn now() -> i64 {
    let t = unsafe { GetSystemTimeAsFileTime() };
    (((t.dwHighDateTime as i64) << 32) | t.dwLowDateTime as i64) / 10_000_000
}

fn one(n: &UserNotification) -> Result<Note> {
    let v = n.Notification()?.Visual()?;
    let b = v.GetBinding(&KnownNotificationBindings::ToastGeneric()?).or_else(|_| v.Bindings()?.GetAt(0))?;
    let t: Vec<String> = b.GetTextElements()?.into_iter().filter_map(|t| t.Text().ok()).map(|t| t.to_string_lossy().trim().to_string()).filter(|t| !t.is_empty()).collect();
    let app = n.AppInfo();
    Ok(Note {
        id: n.Id()?,
        app: app.as_ref().ok().and_then(|a| a.AppUserModelId().ok()).unwrap_or_default().to_string_lossy(),
        name: app.ok().and_then(|a| a.DisplayInfo().ok()?.DisplayName().ok()).unwrap_or_default().to_string_lossy(),
        title: t.first().cloned().unwrap_or_default(),
        body: t.get(1..).unwrap_or_default().join("\n"),
        time: n.CreationTime()?.UniversalTime / 10_000_000,
    })
}

fn read(remove: &[u32]) -> Result<Vec<Note>> {
    if let Some(v) = samples(remove) {
        return Ok(v);
    }
    let l = UserNotificationListener::Current()?;
    let mut s = l.GetAccessStatus()?;
    if s == UserNotificationListenerAccessStatus::Unspecified {
        s = l.RequestAccessAsync()?.join()?; // Windows asks the user
    }
    if s != UserNotificationListenerAccessStatus::Allowed {
        return Err(E_ACCESSDENIED.into());
    }
    for id in remove {
        let _ = l.RemoveNotification(*id);
    }
    let all = l.GetNotificationsAsync(NotificationKinds::Toast)?.join()?;
    Ok(all.into_iter().filter_map(|n| one(&n).ok()).filter(|n| !remove.contains(&n.id)).collect())
}

/// Made-up notifications for tests and pictures, from a file in the settings folder. So the real ones are left alone.
fn samples(remove: &[u32]) -> Option<Vec<Note>> {
    let file = cfg::dir().join("sample-notes.txt");
    let all = fs::read_to_string(&file).ok()?;
    let keep: Vec<&str> = all.lines().filter(|l| !remove.iter().any(|r| l.split('|').next() == Some(&r.to_string()))).collect();
    if !remove.is_empty() {
        let _ = fs::write(&file, keep.join("\n"));
    }
    let note = |l: &&str| {
        let f: Vec<&str> = l.split('|').collect();
        let [id, app, name, ago, title, body] = f[..] else { return None };
        Some(Note { id: id.parse().ok()?, app: app.into(), name: name.into(), title: title.into(), body: body.into(), time: now() - 60 * ago.parse::<i64>().ok()? })
    };
    Some(keep.iter().filter_map(note).collect())
}

/// Removes these notifications, then sends all others to `main`. `ask` comes back with the answer.
pub fn ask(main: HWND, ask: usize, remove: Vec<u32>) {
    let main = main.0 as isize;
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let p = Box::into_raw(Box::new((ask, read(&remove).ok()) as Answer));
        if PostMessageW(Some(HWND(main as *mut _)), crate::NOTES, WPARAM(0), LPARAM(p as isize)).is_err() {
            drop(Box::from_raw(p));
        }
        CoUninitialize();
    });
}
