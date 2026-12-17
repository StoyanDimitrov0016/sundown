//! The local time from Windows, as the schedule's `Now`.

use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};

use chrono::{Datelike, NaiveDate};

use crate::sun::Now;

/// Minutes since 0001-01-01, to subtract local from UTC time.
fn total_minutes(t: &SYSTEMTIME) -> i64 {
    let days = NaiveDate::from_ymd_opt(t.wYear as i32, t.wMonth as u32, t.wDay as u32).map_or(0, |d| d.num_days_from_ce());
    days as i64 * 1440 + t.wHour as i64 * 60 + t.wMinute as i64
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

