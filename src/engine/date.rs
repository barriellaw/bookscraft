//! A small calendar date type (proleptic Gregorian), no time zone.

use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub struct Date {
    pub y: i32,
    pub m: u32,
    pub d: u32,
}

impl Default for Date {
    fn default() -> Self {
        Date::new(2026, 1, 1)
    }
}

pub const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
pub const MONTHS_LONG: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December",
];

impl Date {
    pub const fn new(y: i32, m: u32, d: u32) -> Self {
        Date { y, m, d }
    }

    pub fn is_leap(y: i32) -> bool {
        (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
    }

    pub fn days_in_month(y: i32, m: u32) -> u32 {
        match m {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            _ => {
                if Self::is_leap(y) { 29 } else { 28 }
            }
        }
    }

    pub fn parse(s: &str) -> Option<Date> {
        let mut it = s.trim().split(['-', '/']);
        let y: i32 = it.next()?.trim().parse().ok()?;
        let m: u32 = it.next()?.trim().parse().ok()?;
        let d: u32 = it.next()?.trim().parse().ok()?;
        if it.next().is_some() || !(1..=12).contains(&m) || d == 0 || d > Self::days_in_month(y, m) || !(1900..=2200).contains(&y) {
            return None;
        }
        Some(Date { y, m, d })
    }

    /// Days since 1970-01-01.
    pub fn days(&self) -> i64 {
        let y = if self.m <= 2 { self.y - 1 } else { self.y } as i64;
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let m = self.m as i64;
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + self.d as i64 - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146097 + doe - 719468
    }

    pub fn from_days(z: i64) -> Date {
        let z = z + 719468;
        let era = if z >= 0 { z } else { z - 146096 } / 146097;
        let doe = z - era * 146097;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        Date { y: (if m <= 2 { y + 1 } else { y }) as i32, m, d }
    }

    pub fn add_days(self, n: i64) -> Date {
        Date::from_days(self.days() + n)
    }

    pub fn add_months(self, n: i32) -> Date {
        let total = self.y * 12 + (self.m as i32 - 1) + n;
        let y = total.div_euclid(12);
        let m = (total.rem_euclid(12) + 1) as u32;
        let d = self.d.min(Self::days_in_month(y, m));
        Date { y, m, d }
    }

    pub fn month_start(self) -> Date {
        Date { d: 1, ..self }
    }
    pub fn month_end(self) -> Date {
        Date { d: Self::days_in_month(self.y, self.m), ..self }
    }
    pub fn quarter_start(self) -> Date {
        Date { y: self.y, m: ((self.m - 1) / 3) * 3 + 1, d: 1 }
    }
    pub fn year_start(self) -> Date {
        Date { y: self.y, m: 1, d: 1 }
    }
    /// Monday of this week.
    pub fn week_start(self) -> Date {
        let dow = (self.days() + 3).rem_euclid(7); // 1970-01-01 was Thursday => Mon=0
        self.add_days(-dow)
    }

    pub fn today() -> Date {
        Date::from_days(now_ts().div_euclid(86_400))
    }

    pub fn month_label(self) -> String {
        format!("{} {}", MONTHS[(self.m - 1) as usize], self.y)
    }

    pub fn short(self) -> String {
        format!("{} {}", MONTHS[(self.m - 1) as usize], self.d)
    }

    /// Months between two month starts (b - a).
    pub fn months_between(a: Date, b: Date) -> i32 {
        (b.y - a.y) * 12 + b.m as i32 - a.m as i32
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.y, self.m, self.d)
    }
}

/// Unix seconds -> "2026-11-30 14:03 UTC".
pub fn fmt_ts(ts: i64) -> String {
    let d = Date::from_days(ts.div_euclid(86_400));
    let s = ts.rem_euclid(86_400);
    format!("{} {:02}:{:02} UTC", d, s / 3600, (s % 3600) / 60)
}

/// Current Unix time in seconds. In the browser build this comes from JavaScript's clock,
/// because `SystemTime` isn't available on `wasm32-unknown-unknown`.
pub fn now_ts() -> i64 {
    #[cfg(target_arch = "wasm32")]
    {
        (js_sys::Date::now() / 1000.0) as i64
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calendar_round_trips() {
        let d = Date::new(2026, 11, 30);
        assert_eq!(Date::from_days(d.days()), d);
        assert_eq!(Date::new(1970, 1, 1).days(), 0);
        assert_eq!(Date::new(2026, 1, 31).add_months(1), Date::new(2026, 2, 28));
        assert_eq!(Date::new(2026, 12, 15).add_months(1), Date::new(2027, 1, 15));
        assert_eq!(Date::parse("2026-02-30"), None);
        assert_eq!(Date::parse("2026-02-28"), Some(Date::new(2026, 2, 28)));
        assert_eq!(Date::new(2026, 12, 3).week_start(), Date::new(2026, 11, 30));
    }
}
