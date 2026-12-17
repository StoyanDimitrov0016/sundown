//! A plain-text diagnostic report: everything needed to understand a problem,
//! nothing personal (no coordinates). Saved next to the exe and opened in
//! Notepad from the tray menu, or printed by `sundown report`.

use crate::config::{self, Settings};
use crate::platform::monitor::{Monitors, BRIGHTNESS, CONTRAST};
use crate::platform::{clock, shell, startup};
use crate::problems::{self, Problem};
use crate::schedule::Schedule;
use crate::sun::hhmm;

pub fn build(cfg: &Settings, problems: &[Problem]) -> String {
    let mut r = vec![
        format!("Sundown {} diagnostic report, {}", env!("CARGO_PKG_VERSION"), clock::now().stamp()),
        format!("Windows: {}", shell::windows_version()),
        format!("Folder: {}", without_user_name(&config::dir().to_string_lossy())),
        String::new(),
        "Monitors:".into(),
    ];
    let mons = Monitors::open();
    if mons.len() == 0 {
        r.push("  none found".into());
    }
    for i in 0..mons.len() {
        let vcp = |code| mons.get(i, code).map_or("no answer".into(), |(v, max)| format!("{v}/{max}"));
        r.push(format!("  {}: brightness {}, contrast {}", mons.name(i), vcp(BRIGHTNESS), vcp(CONTRAST)));
    }

    r.push(String::new());
    let location = match (cfg.latitude.is_some(), cfg.location_from_windows) {
        (false, _) => "none",
        (true, true) => "from Windows",
        (true, false) => "set in settings.json",
    };
    r.push(format!("Location: {location}"));
    match Schedule::at(cfg, &clock::now()) {
        Some(s) => r.push(format!(
            "Schedule: sunrise {} sunset {}, up {}-{}, down {}-{}, target now {:.0}%",
            hhmm(s.sunrise), hhmm(s.sunset), hhmm(s.day_start), hhmm(s.day_full), hhmm(s.fade_start), hhmm(s.fade_end), s.level * 100.0
        )),
        None => r.push("Schedule: not running".into()),
    }
    r.push(format!("Start with Windows: {}", startup::enabled()));

    // The settings as the app sees them, without the location.
    let shown = Settings { latitude: None, longitude: None, ..cfg.clone() };
    r.push(String::new());
    r.push("Settings:".into());
    r.push(serde_json::to_string_pretty(&shown).unwrap_or_else(|e| format!("  can't show: {e}")));

    r.push(String::new());
    r.push("Problems now:".into());
    if problems.is_empty() {
        r.push("  none".into());
    }
    r.extend(problems.iter().map(|p| format!("  {}", p.detail())));

    r.push(String::new());
    r.push("Recent log:".into());
    let log = problems::recent(30);
    if log.is_empty() {
        r.push("  empty".into());
    }
    r.extend(log.into_iter().map(|l| format!("  {l}")));
    r.join("\r\n") + "\r\n"
}

/// Write the report next to the exe and open it, so it can be read and copied.
pub fn save_and_open(cfg: &Settings, problems: &[Problem]) -> Result<(), String> {
    let path = config::dir().join("sundown-report.txt");
    std::fs::write(&path, build(cfg, problems)).map_err(|e| format!("{}: {e}", path.display()))?;
    shell::open(&path.to_string_lossy());
    Ok(())
}

/// Replace the user's own folder with %LOCALAPPDATA% / %USERPROFILE%, so the
/// report doesn't carry the Windows user name.
fn without_user_name(path: &str) -> String {
    let mut out = path.to_string();
    for var in ["LOCALAPPDATA", "USERPROFILE"] {
        if let Ok(dir) = std::env::var(var) {
            if !dir.is_empty() && out.to_lowercase().starts_with(&dir.to_lowercase()) {
                out = format!("%{var}%{}", &out[dir.len()..]);
            }
        }
    }
    out
}
