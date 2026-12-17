//! Sunrise and sunset times (the `sunrise` crate does the astronomy), the
//! local clock reading they're based on, and how times are written.
//! Everything is computed on this machine; no network lookups.

use chrono::NaiveDate;
use sunrise::{Coordinates, SolarDay, SolarEvent};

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

impl Now {
    /// "2026-12-16 18:05:42", for log lines.
    pub fn stamp(&self) -> String {
        let secs = ((self.fminute - self.minute as f64) * 60.0) as i32;
        format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", self.year, self.month, self.day, self.minute / 60, self.minute % 60, secs)
    }
}

/// Sunrise and sunset for the given local date, in local minutes since midnight
/// (may fall outside 0..1440 at extreme offsets). None during polar day/night.
pub fn sun_times(now: &Now, lat: f64, lon: f64) -> Option<(i32, i32)> {
    let date = NaiveDate::from_ymd_opt(now.year, now.month, now.day)?;
    let day = SolarDay::new(Coordinates::new(lat, lon)?, date);
    let midnight_utc = date.and_hms_opt(0, 0, 0)?.and_utc().timestamp();
    let local = |event| {
        let utc = day.event_time(event)?.timestamp();
        Some(((utc - midnight_utc) / 60) as i32 + now.utc_offset)
    };
    Some((local(SolarEvent::Sunrise)?, local(SolarEvent::Sunset)?))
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

    fn near(got: i32, h: i32, m: i32) -> bool {
        (got - (h * 60 + m)).abs() <= 3
    }

    #[test]
    fn local_times_west_and_east_of_utc() {
        // Published tables for 16 December. New York is UTC-5; Tokyo is UTC+9,
        // where sunrise falls on the previous day in UTC.
        let (rise, set) = sun_times(&at(2026, 12, 16, 720, -300), 40.71, -74.01).unwrap();
        assert!(near(rise, 7, 14) && near(set, 16, 31), "New York {} - {}", hhmm(rise), hhmm(set));
        let (rise, set) = sun_times(&at(2026, 12, 16, 720, 540), 35.68, 139.69).unwrap();
        assert!(near(rise, 6, 44) && near(set, 16, 29), "Tokyo {} - {}", hhmm(rise), hhmm(set));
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
