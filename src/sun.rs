//! Local clock and sunrise/sunset (NOAA approximation, ~1 minute accuracy).
//! Everything is computed on this machine; no network lookups.

use std::f64::consts::PI;

use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};

pub struct Now {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    /// Local minutes since midnight.
    pub minute: i32,
    /// The same with seconds as a fraction, for smooth drawing.
    pub fminute: f64,
    /// Local time minus UTC, in minutes (includes DST).
    pub utc_offset: i32,
}

fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y } as i64;
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = m as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn total_minutes(t: &SYSTEMTIME) -> i64 {
    days_from_civil(t.wYear as i32, t.wMonth as u32, t.wDay as u32) * 1440
        + t.wHour as i64 * 60
        + t.wMinute as i64
}

impl Now {
    /// "2026-12-16 18:05:42", for log lines.
    pub fn stamp(&self) -> String {
        let secs = ((self.fminute - self.minute as f64) * 60.0) as i32;
        format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", self.year, self.month, self.day, self.minute / 60, self.minute % 60, secs)
    }
}

pub fn now() -> Now {
    let (local, utc) = unsafe {
        let mut l: SYSTEMTIME = std::mem::zeroed();
        let mut u: SYSTEMTIME = std::mem::zeroed();
        GetLocalTime(&mut l);
        GetSystemTime(&mut u);
        (l, u)
    };
    Now {
        year: local.wYear as i32,
        month: local.wMonth as u32,
        day: local.wDay as u32,
        minute: local.wHour as i32 * 60 + local.wMinute as i32,
        fminute: (local.wHour as i32 * 60 + local.wMinute as i32) as f64
            + (local.wSecond as f64 + local.wMilliseconds as f64 / 1000.0) / 60.0,
        utc_offset: (total_minutes(&local) - total_minutes(&utc)) as i32,
    }
}

/// Sunrise and sunset for the given local date, in local minutes since midnight
/// (may fall outside 0..1440 at extreme offsets). None during polar day/night.
pub fn sun_times(now: &Now, lat: f64, lon: f64) -> Option<(i32, i32)> {
    let n = (days_from_civil(now.year, now.month, now.day) - days_from_civil(now.year, 1, 1)) as f64;
    let leap = (now.year % 4 == 0 && now.year % 100 != 0) || now.year % 400 == 0;
    let g = 2.0 * PI / if leap { 366.0 } else { 365.0 } * n; // fractional year at noon
    let eqtime = 229.18
        * (0.000075 + 0.001868 * g.cos() - 0.032077 * g.sin()
            - 0.014615 * (2.0 * g).cos() - 0.040849 * (2.0 * g).sin());
    let decl = 0.006918 - 0.399912 * g.cos() + 0.070257 * g.sin() - 0.006758 * (2.0 * g).cos()
        + 0.000907 * (2.0 * g).sin() - 0.002697 * (3.0 * g).cos() + 0.00148 * (3.0 * g).sin();
    let lat_r = lat.to_radians();
    let cos_ha = (90.833f64.to_radians().cos() / (lat_r.cos() * decl.cos())) - lat_r.tan() * decl.tan();
    if !(-1.0..=1.0).contains(&cos_ha) {
        return None;
    }
    let ha = cos_ha.acos().to_degrees();
    let rise_utc = 720.0 - 4.0 * (lon + ha) - eqtime;
    let set_utc = 720.0 - 4.0 * (lon - ha) - eqtime;
    let off = now.utc_offset as f64;
    Some(((rise_utc + off).round() as i32, (set_utc + off).round() as i32))
}

pub fn hhmm(min: i32) -> String {
    let m = min.rem_euclid(1440);
    format!("{:02}:{:02}", m / 60, m % 60)
}

/// "45 min", "2 h", "1 h 30 min".
pub fn span(mins: i32) -> String {
    let m = mins.max(0);
    match (m / 60, m % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

#[cfg(test)]
pub fn at(year: i32, month: u32, day: u32, minute: i32, utc_offset: i32) -> Now {
    Now { year, month, day, minute, fminute: minute as f64, utc_offset }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn london_mid_december() {
        // Published tables: sunrise 08:02, sunset 15:52 GMT.
        let (rise, set) = sun_times(&at(2026, 12, 16, 720, 0), 51.51, -0.13).unwrap();
        assert!((rise - (8 * 60 + 2)).abs() <= 3, "sunrise {}", hhmm(rise));
        assert!((set - (15 * 60 + 52)).abs() <= 3, "sunset {}", hhmm(set));
    }

    #[test]
    fn polar_night_has_no_sunset() {
        assert!(sun_times(&at(2026, 12, 16, 720, 60), 78.2, 15.6).is_none());
    }

    #[test]
    fn spans() {
        assert_eq!(span(45), "45 min");
        assert_eq!(span(120), "2 h");
        assert_eq!(span(90), "1 h 30 min");
    }
}
