//! The user's settings: `settings.json` next to the executable. The app reads
//! and writes it; editing it by hand is optional.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::light::LightScale;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Light during the day, % of the panel's Light scale.
    pub day_level: u32,
    /// Light at the end of the evening fade, %.
    pub night_level: u32,
    /// The evening fade starts this many minutes after sunset…
    pub fade_start_minutes: i32,
    /// …and takes this long.
    pub fade_minutes: i32,
    /// The morning fade-up starts this many minutes after sunrise…
    pub morning_offset_minutes: i32,
    /// …and takes this long.
    pub rise_minutes: i32,
    /// Follow the schedule.
    pub auto: bool,
    /// Override the Windows location (both must be set).
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    /// Modifier keys for the Up/Down/A shortcuts.
    pub hotkeys: String,
    /// The monitor's contrast at normal brightness, and the lowest it goes when dimming further.
    pub normal_contrast: u32,
    pub darkest_contrast: u32,

    /// True when the coordinates in use came from Windows, not this file.
    #[serde(skip)]
    pub location_from_windows: bool,
    /// Why the file could not be read, if it couldn't (it is then left alone).
    #[serde(skip)]
    pub unreadable: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            day_level: 46,
            night_level: 0,
            fade_start_minutes: 30,
            fade_minutes: 90,
            morning_offset_minutes: 0,
            rise_minutes: 90,
            auto: true,
            latitude: None,
            longitude: None,
            hotkeys: "ctrl+alt+win".into(),
            normal_contrast: 50,
            darkest_contrast: 20,
            location_from_windows: false,
            unreadable: None,
        }
    }
}

/// The folder the executable runs from; settings and caches live here.
pub fn dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn path() -> PathBuf {
    dir().join("settings.json")
}

impl Settings {
    /// Read settings.json; on first run, write the defaults. Falls back to the
    /// Windows location.
    pub fn load() -> Settings {
        let mut s = match std::fs::read_to_string(path()) {
            Ok(text) => Self::parse(&text),
            Err(_) => {
                let s = Settings::default();
                // First run: if this fails, the next change tries again and reports it.
                let _ = s.save();
                s
            }
        };
        if s.latitude.is_none() || s.longitude.is_none() {
            s.use_windows_location(crate::platform::location::cached());
        }
        s
    }

    fn parse(text: &str) -> Settings {
        let mut s = serde_json::from_str::<Settings>(text)
            .unwrap_or_else(|e| Settings { unreadable: Some(e.to_string()), ..Settings::default() });
        s.clamp();
        s
    }

    fn clamp(&mut self) {
        self.day_level = self.day_level.min(100);
        self.night_level = self.night_level.min(100);
        self.fade_minutes = self.fade_minutes.clamp(0, 6 * 60);
        self.fade_start_minutes = self.fade_start_minutes.clamp(-3 * 60, 6 * 60);
        self.rise_minutes = self.rise_minutes.clamp(0, 6 * 60);
        self.morning_offset_minutes = self.morning_offset_minutes.clamp(-3 * 60, 6 * 60);
        self.darkest_contrast = self.darkest_contrast.min(self.normal_contrast);
    }

    /// Write the file, keeping a hand-set location but not one from Windows.
    pub fn save(&self) -> Result<(), String> {
        if self.unreadable.is_some() {
            return Ok(()); // don't overwrite a file the user is fixing by hand
        }
        let mut out = self.clone();
        if out.location_from_windows {
            out.latitude = None;
            out.longitude = None;
        }
        // Plain data always serialises; only the write itself can fail.
        let text = serde_json::to_string_pretty(&out).map_err(|e| e.to_string())?;
        std::fs::write(path(), text + "\n").map_err(|e| e.to_string())
    }

    /// Use a location from Windows unless the file sets one.
    pub fn use_windows_location(&mut self, fix: Option<crate::platform::location::Fix>) {
        if !self.location_from_windows && self.latitude.is_some() && self.longitude.is_some() {
            return;
        }
        self.location_from_windows = true;
        if let Some(f) = fix {
            self.latitude = Some(f.lat);
            self.longitude = Some(f.lon);
        }
    }

    pub fn scale(&self) -> LightScale {
        LightScale { normal_contrast: self.normal_contrast, darkest_contrast: self.darkest_contrast }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_take_defaults() {
        let s = Settings::parse(r#"{ "day_level": 60 }"#);
        assert_eq!(s.day_level, 60);
        assert_eq!(s.fade_minutes, 90);
        assert!(s.unreadable.is_none());
    }

    #[test]
    fn broken_file_is_reported_not_overwritten() {
        let s = Settings::parse("{ day_level: 60 ");
        assert!(s.unreadable.is_some());
    }

    #[test]
    fn out_of_range_values_are_clamped() {
        let s = Settings::parse(r#"{ "day_level": 400, "fade_minutes": -5, "darkest_contrast": 90 }"#);
        assert_eq!((s.day_level, s.fade_minutes, s.darkest_contrast), (100, 0, 50));
    }
}
