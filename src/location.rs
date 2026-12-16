//! Where on Earth this PC is, from Windows' own location service (the same one
//! Night light's "Sunset to sunrise" uses). The last answer is cached next to the
//! exe so start-up and offline use don't wait on it.

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use windows::Devices::Geolocation::{GeolocationAccessStatus, Geolocator, PositionAccuracy};
use windows::Foundation::TimeSpan;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

/// Re-ask Windows after this long, in case the PC has moved.
pub const MAX_AGE: Duration = Duration::from_secs(24 * 3600);

#[derive(Clone, Copy, Debug)]
pub struct Fix {
    pub lat: f64,
    pub lon: f64,
    /// Unix seconds when Windows answered.
    pub at: u64,
}

impl Fix {
    pub fn age(&self) -> Duration {
        Duration::from_secs(now_secs().saturating_sub(self.at))
    }
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn cache_path() -> PathBuf {
    crate::config::path().with_file_name("location.cache")
}

pub fn cached() -> Option<Fix> {
    let text = std::fs::read_to_string(cache_path()).ok()?;
    let mut it = text.split_whitespace();
    let lat = it.next()?.parse().ok()?;
    let lon = it.next()?.parse().ok()?;
    let at = it.next()?.parse().ok()?;
    Some(Fix { lat, lon, at })
}

fn save(f: &Fix) {
    // Only a speed-up for the next start: without it we simply ask Windows again.
    let _ = std::fs::write(cache_path(), format!("{:.4} {:.4} {}\n", f.lat, f.lon, f.at));
}

/// Ask Windows (blocking, up to ~30 s). City-level accuracy is plenty for sunset.
/// Call from a background thread.
pub fn detect() -> Result<Fix, String> {
    unsafe {
        // S_FALSE (already initialised) is fine on this thread, and a real
        // failure surfaces as an error from the Geolocator calls below.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let access = Geolocator::RequestAccessAsync()
        .and_then(|op| op.join())
        .map_err(|e| format!("location unavailable ({})", e.message()))?;
    if access != GeolocationAccessStatus::Allowed {
        return Err("location is turned off in Windows settings".into());
    }
    let g = Geolocator::new().map_err(|e| e.message().to_string())?;
    // Default is what a new Geolocator already uses; this only states it.
    let _ = g.SetDesiredAccuracy(PositionAccuracy::Default);
    // Accept a position up to an hour old; give up after 30 s. (TimeSpan is in 100 ns units.)
    let hour = TimeSpan { duration: 3600 * 10_000_000 };
    let timeout = TimeSpan { duration: 30 * 10_000_000 };
    let pos = g
        .GetGeopositionAsyncWithAgeAndTimeout(hour, timeout)
        .and_then(|op| op.join())
        .and_then(|p| p.Coordinate())
        .and_then(|c| c.Point())
        .and_then(|p| p.Position())
        .map_err(|e| format!("Windows could not find the location ({})", e.message()))?;
    let fix = Fix { lat: pos.Latitude, lon: pos.Longitude, at: now_secs() };
    save(&fix);
    Ok(fix)
}
