//! The app's state and behaviour, apart from any window: settings, the
//! monitor worker, the autopilot, location status. Windows (tray, panel,
//! popup) read a [`View`] and send [`Action`]s; they hold no logic of their own.

use std::cell::RefCell;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use crate::config::Settings;
use crate::platform::monitor::{Cmd, State};
use crate::platform::hotkeys;
use crate::platform::location::{self, Fix};
use crate::problems::{Problem, Problems};
use crate::schedule::{Autopilot, Phase, Schedule};
use crate::sun;

/// Something the user asked for.
pub enum Action {
    /// Set the light (0..=1) by hand.
    Light(f64),
    /// Move the light by this much (+0.05 = 5% brighter).
    Nudge(f64),
    ToggleAuto,
    /// End a pause: follow the schedule again now.
    Resume,
    OpenLocationSettings,
    /// While dragging the settings sliders: applied live, saved with SaveSettings.
    DayLevel(f64),
    NightLevel(f64),
    SaveSettings,
    /// Move one of the fade times by this many minutes.
    Timing(Timing, i32),
    ToggleAutostart,
    /// Save a diagnostic report and open it.
    Report,
}

/// What clicking the line under "Switch automatically" does.
#[derive(Clone, Copy, PartialEq)]
pub enum LineAction {
    None,
    Resume,
    OpenLocationSettings,
}

/// The line under "Switch automatically". Times are local minutes.
#[derive(Clone, Copy)]
pub enum AutoLine {
    Off,
    NoSunset,
    Finding,
    LocationOff,
    Waiting,
    Paused(i32),
    Day(i32),
    Fading(i32),
    Night(i32),
    /// Morning fade-up; reaches day light at this minute.
    Rising(i32),
}

impl AutoLine {
    pub fn text(self) -> String {
        let t = sun::hhmm;
        match self {
            AutoLine::Off => "Off · the light stays as you set it".into(),
            AutoLine::NoSunset => "No sunset today where you are".into(),
            AutoLine::Finding => "Finding your location…".into(),
            AutoLine::LocationOff => "Turn on location in Windows".into(),
            AutoLine::Waiting => "Waiting for your location…".into(),
            AutoLine::Paused(m) => format!("Paused until {} · Resume now", t(m)),
            AutoLine::Day(m) => format!("Fade starts at {}", t(m)),
            AutoLine::Fading(m) => format!("Fading · fully dimmed at {}", t(m)),
            AutoLine::Night(m) => format!("Dimmed · brightens from {}", t(m)),
            AutoLine::Rising(m) => format!("Brightening · full day light at {}", t(m)),
        }
    }

    pub fn action(self) -> LineAction {
        match self {
            AutoLine::Paused(_) => LineAction::Resume,
            AutoLine::LocationOff => LineAction::OpenLocationSettings,
            _ => LineAction::None,
        }
    }

    /// Every kind of line, with the widest time, for layout checks.
    #[cfg(test)]
    pub fn all() -> Vec<AutoLine> {
        let m = 23 * 60 + 58; // "23:58": wide digits
        vec![AutoLine::Off, AutoLine::NoSunset, AutoLine::Finding, AutoLine::LocationOff, AutoLine::Waiting,
             AutoLine::Paused(m), AutoLine::Day(m), AutoLine::Fading(m), AutoLine::Night(m), AutoLine::Rising(m)]
    }
}

/// Where we are in the day/night half-cycle, for the arc in the panel.
pub struct Sky {
    pub day: bool,
    /// 0 = sunrise (day) or sunset (night), 1 = the other end.
    pub t: f64,
    pub left: String,
    pub right: String,
    pub caption: String,
    /// Start and end of the fade along the night arc (0..1).
    pub marks: Vec<f64>,
}

/// The four fade times on the Settings page, each changed with − / +.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Timing {
    /// Morning: when the light starts rising, relative to sunrise.
    RiseStart,
    RiseLength,
    /// Evening: when the light starts dimming, relative to sunset.
    FadeStart,
    FadeLength,
}

impl Timing {
    pub const ALL: [Timing; 4] = [Timing::RiseStart, Timing::RiseLength, Timing::FadeStart, Timing::FadeLength];

    /// Allowed minutes.
    fn range(self) -> (i32, i32) {
        match self {
            Timing::RiseStart | Timing::FadeStart => (-120, 240),
            Timing::RiseLength | Timing::FadeLength => (0, 240),
        }
    }

    fn value(self, cfg: &Settings) -> i32 {
        match self {
            Timing::RiseStart => cfg.morning_offset_minutes,
            Timing::RiseLength => cfg.rise_minutes,
            Timing::FadeStart => cfg.fade_start_minutes,
            Timing::FadeLength => cfg.fade_minutes,
        }
    }

    fn set(self, cfg: &mut Settings, v: i32) {
        let (lo, hi) = self.range();
        let v = v.clamp(lo, hi);
        match self {
            Timing::RiseStart => cfg.morning_offset_minutes = v,
            Timing::RiseLength => cfg.rise_minutes = v,
            Timing::FadeStart => cfg.fade_start_minutes = v,
            Timing::FadeLength => cfg.fade_minutes = v,
        }
    }

    /// The value as the panel shows it: "At sunrise", "2 h 45 min after sunset", "1 h 30 min".
    pub fn text(self, min: i32) -> String {
        let event = match self {
            Timing::RiseStart => "sunrise",
            Timing::FadeStart => "sunset",
            Timing::RiseLength | Timing::FadeLength => {
                return if min == 0 { "Instant".into() } else { sun::span(min) };
            }
        };
        match min {
            0 => format!("At {event}"),
            m if m > 0 => format!("{} after {event}", sun::span(m)),
            m => format!("{} before {event}", sun::span(-m)),
        }
    }

    /// Every value it can take, for checking that each one fits.
    #[cfg(test)]
    pub fn values(self) -> impl Iterator<Item = i32> {
        let (lo, hi) = self.range();
        (lo..=hi).step_by(15)
    }
}

/// Everything the windows show.
pub struct View {
    pub sky: Option<Sky>,
    /// Current light 0..=1, None when no monitor answers.
    pub light: Option<f64>,
    pub auto: bool,
    pub auto_line: String,
    pub line_action: LineAction,
    pub day_level: f64,
    pub night_level: f64,
    /// The fade times, in `Timing::ALL` order.
    pub timings: [i32; 4],
    pub autostart: bool,
    /// Modifier keys of the shortcuts ("Ctrl", "Alt", "Win"); empty = shortcuts off.
    pub shortcut_keys: Vec<String>,
    pub problem: Option<String>,
}

#[derive(Clone, PartialEq)]
enum Locating {
    Idle,
    Busy,
    Failed(String),
}

pub struct App {
    cfg: Settings,
    monitor: Sender<Cmd>,
    state: Arc<Mutex<State>>,
    pilot: Autopilot,
    /// Timer ticks so far, for the once-a-minute monitor re-read.
    ticks: u32,
    /// Whether the monitor worker has finished its first pass.
    first_pass_seen: bool,
    locating: Locating,
    hotkeys: hotkeys::Registered,
    problems: Problems,
    /// Tells the windows to redraw.
    changed: Box<dyn Fn()>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Install the app for this (the UI) thread.
pub fn init(app: App) {
    APP.with(|a| *a.borrow_mut() = Some(app));
}

/// Run `f` on the app; None if it isn't set up or is already in use further up the stack.
pub fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

pub fn act(action: Action) {
    with(|a| a.act(action));
}

impl App {
    pub fn new(monitor: Sender<Cmd>, state: Arc<Mutex<State>>, changed: impl Fn() + 'static) -> App {
        let cfg = Settings::load();
        let mut problems = Problems::default();
        problems.set(&Problem::SettingsUnreadable(String::new()), cfg.unreadable.clone().map(Problem::SettingsUnreadable));
        App {
            cfg,
            monitor,
            state,
            pilot: Autopilot::default(),
            ticks: 0,
            first_pass_seen: false,
            locating: Locating::Idle,
            hotkeys: hotkeys::Registered::default(),
            problems,
            changed: Box::new(changed),
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.cfg
    }

    pub fn set_hotkeys(&mut self, r: hotkeys::Registered) {
        let taken = (!r.taken.is_empty()).then(|| Problem::ShortcutsTaken(r.taken.clone()));
        self.problems.set(&Problem::ShortcutsTaken(Vec::new()), taken);
        self.hotkeys = r;
    }

    /// The monitor worker finished a pass: did any display answer?
    pub fn monitor_checked(&mut self) {
        let st = crate::sync::lock(&self.state).clone();
        let missing = (!st.busy && st.ddc_monitors == 0).then_some(Problem::NoMonitor);
        self.problems.set(&Problem::NoMonitor, missing);
        // At start-up, apply the schedule as soon as the monitor's real values
        // are known. Later passes leave it to the timer, so a write the monitor
        // keeps refusing is retried every 15 s rather than in a tight loop.
        if !st.busy && !self.first_pass_seen {
            self.first_pass_seen = true;
            self.tick();
        }
    }

    fn schedule(&self) -> Option<Schedule> {
        Schedule::at(&self.cfg, &crate::platform::clock::now())
    }

    /// The 15-second timer: follow the schedule, and re-read the monitor about
    /// once a minute to catch one that was switched off and on (it comes back
    /// at its own brightness).
    pub fn timer(&mut self) {
        self.ticks = self.ticks.wrapping_add(1);
        if self.ticks.is_multiple_of(4) {
            self.send(Cmd::Refresh);
        }
        self.tick();
    }

    /// Follow the schedule: ask for the target if the monitor isn't at it.
    pub fn tick(&mut self) {
        if !self.cfg.auto {
            return;
        }
        let Some(sch) = self.schedule() else { return };
        // Only compare with values the monitor actually reported: not while a
        // pass is running, and not when no monitor answers.
        let current = {
            let st = crate::sync::lock(&self.state);
            if st.busy {
                return;
            }
            match (st.b, st.c) {
                (Some(b), Some(c)) => (b, c),
                _ => return,
            }
        };
        let scale = self.cfg.scale();
        if let Some((b, c)) = self.pilot.tick(&sch, |v| scale.to_monitor(v), Some(current)) {
            self.send(Cmd::Set { b: Some(b), c: Some(c) });
        }
    }

    /// Re-read the monitor and re-apply the schedule (after sleep).
    pub fn wake(&mut self) {
        self.send(Cmd::Refresh);
        self.pilot.resume();
        self.tick();
    }

    /// Queue work for the monitor worker. Sending only fails once the worker
    /// has stopped, and it stops only when the process exits (release builds
    /// abort on panic), so there is nobody left to tell.
    fn send(&self, cmd: Cmd) {
        if self.monitor.send(cmd).is_err() {
            debug_assert!(false, "monitor worker stopped while the app is running");
        }
    }

    pub fn act(&mut self, action: Action) {
        let scale = self.cfg.scale();
        match action {
            Action::Light(v) => {
                let (b, c) = scale.to_monitor(v);
                self.by_hand(Cmd::Set { b: Some(b), c: Some(c) });
            }
            Action::Nudge(delta) => self.by_hand(Cmd::Nudge { delta, scale }),
            Action::ToggleAuto => {
                self.cfg.auto = !self.cfg.auto;
                self.settings_changed();
            }
            Action::Resume => {
                self.pilot.resume();
                self.tick();
            }
            Action::OpenLocationSettings => crate::platform::shell::open("ms-settings:privacy-location"),
            Action::DayLevel(v) => {
                self.cfg.day_level = (v * 100.0).round() as u32;
                self.pilot.resume();
                self.tick();
            }
            Action::NightLevel(v) => {
                self.cfg.night_level = (v * 100.0).round() as u32;
                self.pilot.resume();
                self.tick();
            }
            Action::SaveSettings => self.settings_changed(),
            Action::Timing(t, d) => {
                let v = t.value(&self.cfg) + d;
                t.set(&mut self.cfg, v);
                self.settings_changed();
            }
            Action::Report => {
                if let Err(e) = crate::report::save_and_open(&self.cfg, self.problems.all()) {
                    crate::problems::log(&format!("report: {e}"));
                }
            }
            Action::ToggleAutostart => {
                let failed = crate::platform::startup::set(!crate::platform::startup::enabled()).err().map(Problem::Startup);
                self.problems.set(&Problem::Startup(String::new()), failed);
            }
        }
        (self.changed)();
    }

    /// The user set the light: pause the schedule until its next event.
    fn by_hand(&mut self, cmd: Cmd) {
        if self.cfg.auto {
            self.pilot.pause(self.schedule().as_ref());
        }
        self.send(cmd);
    }

    fn settings_changed(&mut self) {
        let failed = self.cfg.save().err().map(Problem::SettingsUnsaved);
        self.problems.set(&Problem::SettingsUnsaved(String::new()), failed);
        self.pilot.resume();
        self.tick();
    }

    // --- location -----------------------------------------------------------

    /// Whether to ask Windows for the location now (and mark it as asked).
    /// `force` asks even if the cached answer is recent.
    pub fn start_locating(&mut self, force: bool) -> bool {
        if !self.cfg.location_from_windows || self.locating == Locating::Busy {
            return false;
        }
        let stale = location::cached().is_none_or(|f| f.age() > location::MAX_AGE);
        if !force && !stale {
            return false;
        }
        self.locating = Locating::Busy;
        true
    }

    pub fn located(&mut self, result: Result<Fix, String>) {
        match result {
            Ok(f) => {
                self.locating = Locating::Idle;
                self.problems.set(&Problem::Location(String::new()), None);
                self.cfg.use_windows_location(Some(f));
                self.tick();
            }
            // Keep using a cached location if there is one; just remember why it failed.
            Err(e) => {
                self.problems.set(&Problem::Location(String::new()), Some(Problem::Location(e.clone())));
                self.locating = Locating::Failed(e);
            }
        }
        (self.changed)();
    }

    // --- what the windows show ----------------------------------------------

    pub fn light(&self) -> Option<f64> {
        let st = crate::sync::lock(&self.state);
        Some(self.cfg.scale().light_for(st.b?, st.c?))
    }

    fn status(&self, sch: Option<&Schedule>) -> &'static str {
        match sch {
            _ if !self.cfg.auto => "Manual",
            _ if self.pilot.paused_until().is_some() => "Paused",
            Some(s) => s.phase.name(),
            None => "Manual",
        }
    }

    fn auto_line(&self, sch: Option<&Schedule>) -> AutoLine {
        if !self.cfg.auto {
            return AutoLine::Off;
        }
        let Some(s) = sch else {
            let has_location = self.cfg.latitude.is_some() && self.cfg.longitude.is_some();
            return match &self.locating {
                _ if has_location => AutoLine::NoSunset,
                Locating::Busy => AutoLine::Finding,
                Locating::Failed(_) => AutoLine::LocationOff,
                Locating::Idle => AutoLine::Waiting,
            };
        };
        if let Some(until) = self.pilot.paused_until() {
            return AutoLine::Paused(until);
        }
        match s.phase {
            Phase::Day => AutoLine::Day(s.fade_start),
            Phase::Fading(_) => AutoLine::Fading(s.fade_end),
            Phase::Night => AutoLine::Night(s.day_start),
            Phase::Rising(_) => AutoLine::Rising(s.day_full),
        }
    }

    pub fn tooltip(&self) -> String {
        let sch = self.schedule();
        let light = self.light().map_or("no monitor".into(), |v| format!("Light {}%", (v * 100.0).round()));
        format!("Sundown · {light} · {}\n{}", self.status(sch.as_ref()), self.auto_line(sch.as_ref()).text())
    }

    pub fn view(&self) -> View {
        let sch = self.schedule();
        let line = self.auto_line(sch.as_ref());
        let shortcut_keys = self.hotkeys.label.split('+').filter(|k| !k.is_empty()).map(String::from).collect();
        View {
            sky: sch.as_ref().map(sky),
            light: self.light(),
            auto: self.cfg.auto,
            auto_line: line.text(),
            line_action: line.action(),
            day_level: self.cfg.day_level as f64 / 100.0,
            night_level: self.cfg.night_level as f64 / 100.0,
            timings: Timing::ALL.map(|t| t.value(&self.cfg)),
            autostart: crate::platform::startup::enabled(),
            shortcut_keys,
            problem: self.problems.headline(),
        }
    }
}

/// The day or night half of the cycle we're in, as positions along the arc.
fn sky(s: &Schedule) -> Sky {
    let now = crate::platform::clock::now();
    let (rise, set, m, fm) = (s.sunrise, s.sunset, now.minute, now.fminute);
    let day_len = (set - rise).rem_euclid(1440).max(1);
    let since_rise = (m - rise).rem_euclid(1440);
    if since_rise < day_len {
        Sky {
            day: true,
            t: ((fm - rise as f64).rem_euclid(1440.0) / day_len as f64).clamp(0.0, 1.0),
            left: format!("Sunrise {}", sun::hhmm(rise)),
            right: format!("Sunset {}", sun::hhmm(set)),
            caption: format!("Sunset in {}", sun::span(day_len - since_rise)),
            marks: Vec::new(),
        }
    } else {
        let len = (1440 - day_len).max(1);
        let along = |at: i32| (at - set).rem_euclid(1440) as f64 / len as f64;
        Sky {
            day: false,
            t: ((fm - set as f64).rem_euclid(1440.0) / len as f64).clamp(0.0, 1.0),
            left: format!("Sunset {}", sun::hhmm(set)),
            right: format!("Sunrise {}", sun::hhmm(rise)),
            caption: format!("Sunrise in {}", sun::span(len - (m - set).rem_euclid(1440))),
            marks: [along(s.day_start), along(s.day_full), along(s.fade_start), along(s.fade_end)].into_iter().filter(|u| *u < 1.0).collect(),
        }
    }
}
