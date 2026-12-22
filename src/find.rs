//! What the search box finds: matching rules, a small calculator, Windows settings pages and files.
use std::sync::mpsc::Receiver;
use windows::{
    Win32::{
        Foundation::*,
        System::{Com::*, Ole::OleInitialize, Variant::*},
        UI::WindowsAndMessaging::*,
    },
    core::*,
};

/// How well `name` matches what was typed. 0 means no match; higher is better.
pub fn score(name: &str, typed: &str) -> u32 {
    let (n, q) = (name.to_lowercase(), typed.trim().to_lowercase());
    if q.is_empty() {
        return 0;
    }
    let short = 40u32.saturating_sub(n.chars().count() as u32); // shorter names win ties
    if n == q {
        return 1000;
    }
    if n.starts_with(&q) {
        return 800 + short;
    }
    let words = || n.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty());
    if words().any(|w| w.starts_with(&q)) {
        return 600 + short;
    }
    let initials: String = words().filter_map(|w| w.chars().next()).collect();
    if q.chars().count() > 1 && initials.starts_with(&q) {
        return 500 + short;
    }
    if q.contains(' ') && q.split_whitespace().all(|p| words().any(|w| w.starts_with(p))) {
        return 450 + short;
    }
    if n.contains(&q) {
        return 300 + short;
    }
    // letters in order, for quick typing such as "vsc"
    let mut it = n.chars();
    if q.chars().count() > 2 && q.chars().all(|c| it.any(|x| x == c)) { 100 + short } else { 0 }
}

/// Works out sums such as "2*(3+4)^2" or "15% * 80". None when it is not a sum.
pub fn calc(s: &str) -> Option<f64> {
    let t: Vec<char> = s.chars().filter(|c| !c.is_whitespace() && *c != ',').map(|c| match c { '×' | 'x' => '*', '÷' => '/', c => c }).collect();
    if !t.iter().any(|c| c.is_ascii_digit()) || !t.iter().skip(1).any(|c| "+-*/^%".contains(*c)) {
        return None;
    }
    struct P<'a>(&'a [char], usize, u32);
    impl P<'_> {
        fn peek(&self) -> Option<char> {
            self.0.get(self.1).copied()
        }
        fn eat(&mut self, c: char) -> bool {
            let y = self.peek() == Some(c);
            self.1 += y as usize;
            y
        }
        fn sum(&mut self) -> Option<f64> {
            let mut v = self.product()?;
            loop {
                if self.eat('+') { v += self.product()? } else if self.eat('-') { v -= self.product()? } else { return Some(v) }
            }
        }
        fn product(&mut self) -> Option<f64> {
            let mut v = self.sign()?;
            loop {
                if self.eat('*') { v *= self.sign()? } else if self.eat('/') { v /= self.sign()? } else { return Some(v) }
            }
        }
        fn sign(&mut self) -> Option<f64> {
            self.2 += 1;
            if self.2 > 200 {
                return None; // absurdly nested input
            }
            if self.eat('-') { Some(-self.sign()?) } else if self.eat('+') { self.sign() } else { self.power() }
        }
        fn power(&mut self) -> Option<f64> {
            let mut b = self.atom()?;
            while self.eat('%') {
                b /= 100.0;
            }
            if self.eat('^') { Some(b.powf(self.sign()?)) } else { Some(b) }
        }
        fn atom(&mut self) -> Option<f64> {
            if self.eat('(') {
                let v = self.sum()?;
                return self.eat(')').then_some(v);
            }
            let a = self.1;
            while self.peek().is_some_and(|c| c.is_ascii_digit() || c == '.') {
                self.1 += 1;
            }
            self.0[a..self.1].iter().collect::<String>().parse().ok()
        }
    }
    let mut p = P(&t, 0, 0);
    let v = p.sum()?;
    (p.1 == t.len() && v.is_finite()).then_some(v)
}

pub fn pretty(v: f64) -> String {
    let s = format!("{:.10}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

pub const SETTINGS: &[(&str, &str)] = &[
    ("Wi-Fi", "ms-settings:network-wifi"),
    ("Bluetooth", "ms-settings:bluetooth"),
    ("Network", "ms-settings:network"),
    ("Display", "ms-settings:display"),
    ("Night Light", "ms-settings:nightlight"),
    ("Sound", "ms-settings:sound"),
    ("Notifications", "ms-settings:notifications"),
    ("Focus", "ms-settings:quiethours"),
    ("Power and Battery", "ms-settings:powersleep"),
    ("Storage", "ms-settings:storagesense"),
    ("Installed Apps", "ms-settings:appsfeatures"),
    ("Startup Apps", "ms-settings:startupapps"),
    ("Default Apps", "ms-settings:defaultapps"),
    ("Wallpaper", "ms-settings:personalization-background"),
    ("Colors and Dark Mode", "ms-settings:colors"),
    ("Lock Screen", "ms-settings:lockscreen"),
    ("Mouse", "ms-settings:mousetouchpad"),
    ("Touchpad", "ms-settings:devices-touchpad"),
    ("Keyboard", "ms-settings:typing"),
    ("Printers", "ms-settings:printers"),
    ("Date and Time", "ms-settings:dateandtime"),
    ("Language", "ms-settings:regionlanguage"),
    ("Privacy", "ms-settings:privacy"),
    ("Windows Update", "ms-settings:windowsupdate"),
    ("About This PC", "ms-settings:about"),
];

/// Percent-encodes text for a web address.
pub fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// The query for the Windows file index. Everything that could change its meaning is removed.
pub fn file_query(typed: &str) -> Option<String> {
    let words: Vec<String> = typed
        .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '-'))
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .take(6)
        .map(|w| format!("CONTAINS(System.FileName, '\"{w}*\"')"))
        .collect();
    (!words.is_empty()).then(|| {
        format!("SELECT TOP 60 System.ItemNameDisplay, System.ItemPathDisplay FROM SystemIndex WHERE SCOPE='file:' AND {} ORDER BY System.DateModified DESC", words.join(" AND "))
    })
}

/// Files that belong to programs rather than to the person.
pub fn is_noise(path: &str) -> bool {
    let p = path.to_lowercase();
    const PARTS: &[&str] = &["\\appdata\\", "\\programdata\\", "\\program files", "\\windows\\", "\\node_modules\\", "\\site-packages\\", "\\miniconda3\\", "\\anaconda3\\", "\\__pycache__\\", "\\venv\\", "\\target\\", "\\$recycle.bin\\", "\\."];
    PARTS.iter().any(|x| p.contains(x)) || p.ends_with(".pyc") || p.ends_with(".lnk")
}

/// (number of the search this answers, [(name, path)])
pub type Found = (u32, Vec<(String, String)>);

/// Answers file searches until the search window closes. Runs on its own thread.
pub fn file_worker(jobs: Receiver<(u32, String)>, to: isize, msg: u32) {
    unsafe {
        let _ = OleInitialize(None);
        let Ok(db) = connect() else { return };
        while let Ok(mut job) = jobs.recv() {
            while let Ok(newer) = jobs.try_recv() {
                job = newer; // only the latest text matters
            }
            let found = file_query(&job.1).and_then(|q| ask(&db, &q).ok()).unwrap_or_default();
            let p = Box::into_raw(Box::new((job.0, found) as Found));
            if PostMessageW(Some(HWND(to as *mut _)), msg, WPARAM(0), LPARAM(p as isize)).is_err() {
                drop(Box::from_raw(p));
            }
        }
        let _ = call(&db, w!("Close"), DISPATCH_METHOD, &mut []);
    }
}

fn connect() -> Result<IDispatch> {
    unsafe {
        let id = CLSIDFromProgID(w!("ADODB.Connection"))?;
        let db: IDispatch = CoCreateInstance(&id, None, CLSCTX_INPROC_SERVER)?;
        call(&db, w!("Open"), DISPATCH_METHOD, &mut [VARIANT::from("Provider=Search.CollatorDSO;Extended Properties='Application=Windows';")])?;
        Ok(db)
    }
}

fn ask(db: &IDispatch, sql: &str) -> Result<Vec<(String, String)>> {
    let mut v = vec![];
    let rs = IDispatch::try_from(&call(db, w!("Execute"), DISPATCH_METHOD, &mut [VARIANT::from(sql)])?)?;
    while !bool::try_from(&call(&rs, w!("EOF"), DISPATCH_PROPERTYGET, &mut [])?)? {
        let col = |n: i32| -> Result<String> {
            let f = IDispatch::try_from(&call(&rs, w!("Fields"), DISPATCH_PROPERTYGET, &mut [])?)?;
            let i = IDispatch::try_from(&call(&f, w!("Item"), DISPATCH_PROPERTYGET, &mut [VARIANT::from(n)])?)?;
            Ok(BSTR::try_from(&call(&i, w!("Value"), DISPATCH_PROPERTYGET, &mut [])?)?.to_string())
        };
        let hit = (col(0)?, col(1)?);
        if !is_noise(&hit.1) {
            v.push(hit);
            if v.len() == 4 {
                break;
            }
        }
        call(&rs, w!("MoveNext"), DISPATCH_METHOD, &mut [])?;
    }
    let _ = call(&rs, w!("Close"), DISPATCH_METHOD, &mut []);
    Ok(v)
}

/// Calls a method or reads a property by name.
fn call(d: &IDispatch, name: PCWSTR, how: DISPATCH_FLAGS, args: &mut [VARIANT]) -> Result<VARIANT> {
    unsafe {
        let mut id = 0;
        d.GetIDsOfNames(&GUID::zeroed(), &name, 1, 0x409, &mut id)?;
        args.reverse();
        let p = DISPPARAMS { rgvarg: args.as_mut_ptr(), cArgs: args.len() as u32, ..Default::default() };
        let mut out = VARIANT::default();
        d.Invoke(id, &GUID::zeroed(), 0x409, how, &p, Some(&mut out), None, None)?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums() {
        let ok = |s: &str, v: f64| assert!((calc(s).unwrap() - v).abs() < 1e-9, "{s} gave {:?}", calc(s));
        ok("2+3*4", 14.0);
        ok("2*(3+4)^2", 98.0);
        ok("-2^2", -4.0);
        ok("2^3^2", 512.0);
        ok("15% * 80", 12.0);
        ok("1,200 / 4", 300.0);
        ok("10 - 4 - 3", 3.0);
        ok("7 x 6", 42.0);
    }

    #[test]
    fn not_sums() {
        for s in ["", "42", "1/0", "2+", "(1+2", "abc", "c++", "3 apples", "1..2+1", "wi-fi", "-5"] {
            assert_eq!(calc(s), None, "{s}");
        }
        assert_eq!(calc(&format!("{}1+1", "(".repeat(5000))), None);
    }

    #[test]
    fn numbers_look_right() {
        assert_eq!(pretty(0.1 + 0.2), "0.3");
        assert_eq!(pretty(100.0), "100");
        assert_eq!(pretty(-0.0), "0");
    }

    #[test]
    fn better_matches_score_higher() {
        assert!(score("Settings", "settings") > score("Settings Helper", "settings"));
        assert!(score("Visual Studio Code", "visual") > score("Some Visual Tool", "visual"));
        assert!(score("Visual Studio Code", "vsc") > score("Extravascular", "vsc"));
        assert!(score("Microsoft Edge", "edge") > score("Knowledge Base", "edge"));
        assert_eq!(score("Paint", "zzz"), 0);
        assert_eq!(score("Paint", "  "), 0);
        assert!(score("Visual Studio Code", "studio code") > 0);
    }

    #[test]
    fn file_queries_cannot_be_broken_by_typing() {
        assert_eq!(file_query("' OR 1=1 --\"*"), Some(file_query("OR 1 1").unwrap()));
        assert_eq!(file_query("'\"%*;"), None);
        assert!(file_query("my report.docx").unwrap().contains("\"docx*\""));
    }

    #[test]
    fn program_files_are_left_out() {
        for p in ["C:\\Users\\me\\AppData\\Local\\x.txt", "D:\\web\\node_modules\\a\\readme.md", "C:\\Program Files (x86)\\a.txt", "D:\\p\\.git\\config", "D:\\a.PYC"] {
            assert!(is_noise(p), "{p}");
        }
        for p in ["C:\\Users\\me\\Documents\\report.docx", "D:\\codes\\windows-notes\\readme.md", "D:\\targets.xlsx"] {
            assert!(!is_noise(p), "{p}");
        }
    }

    #[test]
    fn web_text_is_encoded() {
        assert_eq!(encode("a b&c=é"), "a%20b%26c%3D%C3%A9");
    }
}
