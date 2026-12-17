//! Everything that can go wrong, as one closed list.
//!
//! The app is small and talks to a handful of known things (one monitor over
//! DDC/CI, a settings file, the Run key, hotkeys, Windows location), so the
//! failures are known too. Each has a fixed, user-facing message; the OS
//! detail is kept only for the log (`sundown.log` next to the exe) and the
//! diagnostic report.

use std::io::Write;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    /// No display answered DDC/CI (cable, monitor menu setting, or a laptop panel).
    NoMonitor,
    /// settings.json is not valid JSON; the detail says where.
    SettingsUnreadable(String),
    /// settings.json could not be written.
    SettingsUnsaved(String),
    /// The "open when Windows starts" entry could not be changed.
    Startup(String),
    /// Another app owns these shortcuts, e.g. ["Ctrl+Alt+Win+Up"].
    ShortcutsTaken(Vec<String>),
    /// Windows wouldn't give a location; the auto line already says so.
    Location(String),
}

impl Problem {
    /// What the panel shows. None for problems shown elsewhere.
    pub fn message(&self) -> Option<String> {
        Some(match self {
            Problem::NoMonitor => "No monitor answered. Turn on DDC/CI in the monitor's menu.".into(),
            Problem::SettingsUnreadable(e) => format!("settings.json has an error ({e}). Using defaults."),
            Problem::SettingsUnsaved(_) => "Couldn't save settings.json. Changes last until exit.".into(),
            Problem::Startup(_) => "Couldn't change the start-up entry.".into(),
            Problem::ShortcutsTaken(keys) => format!("{} is taken by another app.", keys.join(", ")),
            Problem::Location(_) => return None,
        })
    }

    /// The full story, for the log and the report.
    pub fn detail(&self) -> String {
        match self {
            Problem::SettingsUnsaved(e) | Problem::Startup(e) | Problem::Location(e) => format!("{self:?}: {e}"),
            _ => format!("{self:?}"),
        }
    }

    /// Problems of the same kind replace each other; this is the kind, in panel priority.
    fn kind(&self) -> u8 {
        match self {
            Problem::NoMonitor => 0,
            Problem::SettingsUnreadable(_) => 1,
            Problem::SettingsUnsaved(_) => 2,
            Problem::Startup(_) => 3,
            Problem::ShortcutsTaken(_) => 4,
            Problem::Location(_) => 5,
        }
    }
}

/// The problems happening now.
#[derive(Default)]
pub struct Problems {
    now: Vec<Problem>,
}

impl Problems {
    /// `Some(p)`: p is happening (logged when new). `None`: the kind of `like` is fixed.
    pub fn set(&mut self, like: &Problem, now: Option<Problem>) {
        let kind = like.kind();
        match now {
            Some(p) => {
                if !self.now.contains(&p) {
                    log(&p.detail());
                    self.now.retain(|q| q.kind() != kind);
                    self.now.push(p);
                    self.now.sort_by_key(Problem::kind);
                }
            }
            None => self.now.retain(|q| q.kind() != kind),
        }
    }

    /// The most important one the panel should show.
    pub fn headline(&self) -> Option<String> {
        self.now.iter().find_map(Problem::message)
    }

    pub fn all(&self) -> &[Problem] {
        &self.now
    }
}

pub fn log_path() -> PathBuf {
    crate::config::dir().join("sundown.log")
}

/// Past this size the log keeps only its newer half.
const LOG_LIMIT: usize = 64 * 1024;

/// Append a timestamped line to sundown.log. Logging must never become a
/// problem of its own, so a log that can't be written is skipped.
pub fn log(line: &str) {
    let path = log_path();
    if let Ok(old) = std::fs::read_to_string(&path) {
        if old.len() > LOG_LIMIT {
            let half = old.len() / 2;
            let cut = old[half..].find('\n').map_or(old.len(), |i| half + i + 1);
            let _ = std::fs::write(&path, &old[cut..]);
        }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{} {}", crate::platform::clock::now().stamp(), line.replace('\n', " "));
    }
}

/// The last `n` lines of the log.
pub fn recent(n: usize) -> Vec<String> {
    let text = std::fs::read_to_string(log_path()).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..].iter().map(|l| l.to_string()).collect()
}

/// One of each problem, with long details, for tests.
#[cfg(test)]
pub fn examples() -> Vec<Problem> {
    vec![
        Problem::NoMonitor,
        Problem::SettingsUnreadable("expected `,` at line 12 column 5".into()),
        Problem::SettingsUnsaved("Access is denied. (os error 5)".into()),
        Problem::Startup("saving the start-up entry failed: Access is denied.".into()),
        Problem::ShortcutsTaken(vec!["Ctrl+Alt+Win+Up".into(), "Ctrl+Alt+Win+Down".into(), "Ctrl+Alt+Win+A".into()]),
        Problem::Location("Location is turned off".into()),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problems(list: &[Problem]) -> Problems {
        Problems { now: list.to_vec() } // built directly: `set` would write the log
    }

    #[test]
    fn same_kind_replaces_and_none_clears() {
        let mut p = problems(&[Problem::NoMonitor, Problem::Startup("a".into())]);
        p.set(&Problem::NoMonitor, None);
        assert_eq!(p.all(), &[Problem::Startup("a".into())]);
        p.set(&Problem::Startup(String::new()), None);
        assert!(p.all().is_empty());
    }

    #[test]
    fn headline_skips_problems_shown_elsewhere() {
        let p = problems(&[Problem::Location("off".into())]);
        assert_eq!(p.headline(), None);
        let p = problems(&[Problem::NoMonitor, Problem::Location("off".into())]);
        assert!(p.headline().is_some_and(|m| m.contains("DDC/CI")));
    }
}
