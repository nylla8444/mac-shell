//! Settings: a small text file the user can edit. Missing or broken values fall back to defaults.
use std::{collections::HashMap, fs, path::PathBuf, time::SystemTime};

pub const DEFAULT: &str = include_str!("../config.default.toml");

#[derive(Clone, Default)]
pub struct Cfg {
    map: HashMap<String, String>,
    pub stamp: Option<SystemTime>,
}

pub fn dir() -> PathBuf {
    if let Some(d) = std::env::var_os("MAC_SHELL_CONFIG") {
        return d.into();
    }
    PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(".config").join("mac-shell")
}

pub fn file() -> PathBuf {
    dir().join("config.toml")
}

pub fn stamp() -> Option<SystemTime> {
    fs::metadata(file()).and_then(|m| m.modified()).ok()
}

impl Cfg {
    pub fn load() -> Self {
        let f = file();
        if !f.exists() {
            let _ = fs::create_dir_all(dir());
            let _ = fs::write(&f, DEFAULT);
        }
        let mut c = Self::parse(&fs::read_to_string(&f).unwrap_or_default());
        c.stamp = stamp();
        c
    }

    pub fn parse(text: &str) -> Self {
        let mut map = HashMap::new();
        let mut section = String::new();
        for line in text.trim_start_matches('\u{feff}').lines() {
            let line = strip_comment(line).trim();
            if let Some(s) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                section = s.trim().to_string();
            } else if let Some((k, v)) = line.split_once('=') {
                let v = v.trim();
                let v = v.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(v);
                map.insert(format!("{section}.{}", k.trim()), v.to_string());
            }
        }
        Self { map, stamp: None }
    }

    pub fn s(&self, k: &str, d: &str) -> String {
        self.map.get(k).cloned().unwrap_or_else(|| d.to_string())
    }
    /// A number, kept inside a safe range so a typo cannot break the desktop.
    pub fn n(&self, k: &str, d: f32, min: f32, max: f32) -> f32 {
        self.map.get(k).and_then(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite()).unwrap_or(d).clamp(min, max)
    }
    pub fn b(&self, k: &str, d: bool) -> bool {
        match self.map.get(k).map(String::as_str) {
            Some("true" | "yes" | "on" | "1") => true,
            Some("false" | "no" | "off" | "0") => false,
            _ => d,
        }
    }
}

fn strip_comment(l: &str) -> &str {
    let mut quoted = false;
    for (i, c) in l.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '#' if !quoted => return &l[..i],
            _ => {}
        }
    }
    l
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_sections_strings_and_comments() {
        let c = Cfg::parse("# top\n[bar]\nheight = 28 # px\nclock = \"h:mm # tt\"\nshow = off\n");
        assert_eq!(c.n("bar.height", 30.0, 20.0, 60.0), 28.0);
        assert_eq!(c.s("bar.clock", ""), "h:mm # tt");
        assert!(!c.b("bar.show", true));
    }

    #[test]
    fn bad_values_fall_back_and_clamp() {
        let c = Cfg::parse("[dock]\nsize = huge\nmagnify = 900\nautohide = maybe\ngap = NaN");
        assert_eq!(c.n("dock.size", 52.0, 24.0, 128.0), 52.0);
        assert_eq!(c.n("dock.magnify", 1.5, 1.0, 2.5), 2.5);
        assert!(!c.b("dock.autohide", false));
        assert_eq!(c.n("dock.gap", 8.0, 0.0, 40.0), 8.0);
    }

    #[test]
    fn default_file_is_valid() {
        let c = Cfg::parse(DEFAULT);
        assert!(c.b("bar.enabled", false));
        assert!(c.b("dock.enabled", false));
        assert_eq!(c.s("search.hotkey", ""), "alt+space");
    }
}
