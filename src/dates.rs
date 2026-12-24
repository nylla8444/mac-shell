//! Calendar sums, and dates in the user's own language.
use crate::win::wide;
use windows::{
    Win32::{Foundation::SYSTEMTIME, Globalization::*},
    core::*,
};

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Month {
    pub year: i32,
    pub month: i32, // 1 to 12
}

impl Month {
    pub fn add(self, n: i32) -> Self {
        let m = self.year * 12 + self.month - 1 + n;
        Self { year: m.div_euclid(12), month: m.rem_euclid(12) + 1 }
    }

    pub fn days(self) -> i32 {
        match self.month {
            2 if self.year % 4 == 0 && (self.year % 100 != 0 || self.year % 400 == 0) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }

    /// Weekday of the first day, 0 is Monday.
    pub fn starts(self) -> i32 {
        // Zeller's congruence counts January and February with the year before, and Saturday as 0.
        let (y, m) = if self.month < 3 { (self.year - 1, self.month + 12) } else { (self.year, self.month) };
        (1 + 13 * (m + 1) / 5 + y + y / 4 - y / 100 + y / 400 + 5).rem_euclid(7)
    }

    /// The 42 days a calendar page shows, and whether each belongs to this month. Weeks start on `first`.
    pub fn page(self, first: i32) -> Vec<(i32, bool)> {
        let (before, own, last) = ((self.starts() - first).rem_euclid(7), self.days(), self.add(-1).days());
        (0..42).map(|i| i - before + 1).map(|d| if d < 1 { (last + d, false) } else if d > own { (d - own, false) } else { (d, true) }).collect()
    }

    /// For example "December 2026".
    pub fn title(self) -> String {
        name(&SYSTEMTIME { wYear: self.year as u16, wMonth: self.month as u16, wDay: 1, ..Default::default() }, "MMMM yyyy")
    }
}

pub fn name(t: &SYSTEMTIME, format: &str) -> String {
    let mut b = [0u16; 80];
    let n = unsafe { GetDateFormatEx(PCWSTR::null(), ENUM_DATE_FORMATS_FLAGS(0), Some(t), PCWSTR(wide(format).as_ptr()), Some(&mut b), PCWSTR::null()) };
    String::from_utf16_lossy(&b[..(n.max(1) - 1) as usize])
}

fn local(what: u32) -> String {
    let mut b = [0u16; 80];
    let n = unsafe { GetLocaleInfoEx(PCWSTR::null(), what, Some(&mut b)) };
    String::from_utf16_lossy(&b[..(n.max(1) - 1) as usize])
}

/// The day weeks start on, 0 is Monday.
pub fn first_day() -> i32 {
    local(LOCALE_IFIRSTDAYOFWEEK).parse().unwrap_or(6)
}

/// Short names of the days, Monday first.
pub fn day_names() -> Vec<String> {
    (0..7).map(|i| local(LOCALE_SSHORTESTDAYNAME1 + i)).collect()
}

/// How long ago something was, in as few letters as possible.
pub fn ago(seconds: i64) -> String {
    match seconds / 60 {
        ..1 => "now".into(),
        m @ 1..60 => format!("{m}m ago"),
        m @ 60..1440 => format!("{}h ago", m / 60),
        m @ 1440..2880 => format!("{} day ago", m / 1440),
        m => format!("{} days ago", m / 1440),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months_are_right() {
        let m = |year, month| Month { year, month };
        // Known days: 1 January 2000 was a Saturday, 1 December 2026 a Tuesday, 1 February 2024 a Thursday.
        assert_eq!((m(2000, 1).starts(), m(2026, 12).starts(), m(2024, 2).starts()), (5, 1, 3));
        assert_eq!((m(2024, 2).days(), m(2026, 2).days(), m(1900, 2).days(), m(2000, 2).days()), (29, 28, 28, 29));
        assert_eq!((m(2026, 12).add(1), m(2026, 1).add(-1), m(2026, 12).add(-24)), (m(2027, 1), m(2025, 12), m(2024, 12)));
        // Every month must start the day after the one before it ended.
        for i in 0..4800 {
            let (a, b) = (m(1900, 1).add(i), m(1900, 1).add(i + 1));
            assert_eq!((a.starts() + a.days()) % 7, b.starts(), "{a:?}");
        }
    }

    #[test]
    fn a_page_holds_the_whole_month_in_order() {
        for first in 0..7 {
            for i in 0..60 {
                let m = Month { year: 2024, month: 1 }.add(i);
                let p = m.page(first);
                assert_eq!(p.len(), 42);
                let own: Vec<i32> = p.iter().filter(|d| d.1).map(|d| d.0).collect();
                assert_eq!(own, (1..=m.days()).collect::<Vec<_>>());
                let at = p.iter().position(|d| *d == (1, true)).unwrap() as i32;
                assert!(at < 7);
                assert_eq!((first + at) % 7, m.starts());
            }
        }
    }

    #[test]
    fn times_are_short() {
        let t: Vec<String> = [0, 59, 60, 3599, 3600, 86399, 86400, 200000].map(ago).into();
        assert_eq!(t, ["now", "now", "1m ago", "59m ago", "1h ago", "23h ago", "1 day ago", "2 days ago"]);
    }
}
