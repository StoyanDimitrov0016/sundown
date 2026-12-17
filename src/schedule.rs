//! When the light changes: the day/fade/night plan for today, and the
//! autopilot that follows it but steps aside when you change the light by hand.

use crate::config::Settings;
use crate::sun::{self, Now};

/// Where the plan is right now.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase {
    Day,
    /// Evening: 0.0 at the start of the fade, 1.0 when fully dimmed.
    Fading(f64),
    Night,
    /// Morning: 0.0 at sunrise, 1.0 at full day light.
    Rising(f64),
}

impl Phase {
    pub fn name(self) -> &'static str {
        match self {
            Phase::Day => "Day",
            Phase::Fading(_) => "Fading",
            Phase::Night => "Night",
            Phase::Rising(_) => "Brightening",
        }
    }
}

/// Today's plan at one moment. All times are local minutes since midnight.
#[derive(Debug)]
pub struct Schedule {
    pub phase: Phase,
    /// Target light, 0..=1.
    pub level: f64,
    pub sunrise: i32,
    pub sunset: i32,
    /// The morning fade-up starts here (sunrise + offset) and reaches day light at `day_full`.
    pub day_start: i32,
    pub day_full: i32,
    pub fade_start: i32,
    pub fade_end: i32,
    /// The next event: (minute, what happens).
    pub next: (i32, &'static str),
}

impl Schedule {
    /// None until the location is known, or on days without a sunset (polar regions).
    pub fn at(cfg: &Settings, now: &Now) -> Option<Schedule> {
        let (rise, set) = sun::sun_times(now, cfg.latitude?, cfg.longitude?)?;
        let day_start = (rise + cfg.morning_offset_minutes).rem_euclid(1440);
        let fade_start = (set + cfg.fade_start_minutes).rem_euclid(1440);
        let fade_end = (fade_start + cfg.fade_minutes.max(0)).rem_euclid(1440);
        let day = cfg.day_level as f64 / 100.0;
        let night = cfg.night_level as f64 / 100.0;

        // Walk forward from the evening fade: fade down, night, fade up, day.
        // Both fades take `fade_minutes`, shortened if the day or night is shorter.
        let since_fade = (now.fminute - fade_start as f64).rem_euclid(1440.0);
        let to_day = (day_start - fade_start).rem_euclid(1440) as f64;
        let minutes = cfg.fade_minutes.max(0) as f64;
        let fade_len = minutes.min(to_day);
        let rise_len = minutes.min(1440.0 - to_day);
        let day_full = (day_start + rise_len as i32).rem_euclid(1440);
        // smoothstep: gentle at both ends, so no step is ever noticeable
        let ease = |t: f64| t * t * (3.0 - 2.0 * t);
        let (phase, level, next) = if since_fade < fade_len {
            let t = since_fade / fade_len.max(1.0);
            (Phase::Fading(t), day + (night - day) * ease(t), (fade_end, "Fully dimmed"))
        } else if since_fade < to_day {
            (Phase::Night, night, (day_start, "Brightening starts"))
        } else if since_fade < to_day + rise_len {
            let t = (since_fade - to_day) / rise_len.max(1.0);
            (Phase::Rising(t), night + (day - night) * ease(t), (day_full, "Full day light"))
        } else {
            (Phase::Day, day, (fade_start, "Fade starts"))
        };
        Some(Schedule {
            phase,
            level,
            sunrise: rise.rem_euclid(1440),
            sunset: set.rem_euclid(1440),
            day_start,
            day_full,
            fade_start,
            fade_end,
            next,
        })
    }
}

/// Follows the schedule: whenever the monitor isn't at the target, it asks
/// for the target. Comparing with what the monitor reports, not with what was
/// last asked for, also repairs a write that failed and a monitor that reset
/// itself after being switched off. A manual change pauses it until the
/// schedule's next event; then it takes over again.
#[derive(Default)]
pub struct Autopilot {
    /// Paused: the minute of the event that was next when the pause began.
    paused_until: Option<i32>,
}

impl Autopilot {
    /// Monitor values to write now, if any. `target` maps a light level to
    /// them; `current` is what the monitor last reported.
    pub fn tick(&mut self, sch: &Schedule, target: impl Fn(f64) -> (u32, u32), current: Option<(u32, u32)>) -> Option<(u32, u32)> {
        if let Some(until) = self.paused_until {
            if until == sch.next.0 {
                return None;
            }
            self.resume(); // the schedule moved on
        }
        let want = target(sch.level);
        (current != Some(want)).then_some(want)
    }

    /// The user set the light: stay out of the way until the next event.
    pub fn pause(&mut self, sch: Option<&Schedule>) {
        self.paused_until = sch.map(|s| s.next.0);
    }

    /// Take over again at the next tick.
    pub fn resume(&mut self) {
        self.paused_until = None;
    }

    pub fn paused_until(&self) -> Option<i32> {
        self.paused_until
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sun::at;

    fn london() -> Settings {
        Settings { latitude: Some(51.51), longitude: Some(-0.13), ..Settings::default() }
    }

    fn at_min(m: i32) -> Now {
        at(2026, 12, 16, m, 0)
    }

    #[test]
    fn phases_through_the_day() {
        let cfg = london();
        let noon = Schedule::at(&cfg, &at_min(12 * 60)).unwrap();
        assert_eq!(noon.phase, Phase::Day);
        assert_eq!(noon.level, 0.46);
        assert_eq!(noon.fade_start, noon.sunset + 30);
        assert_eq!(noon.next, (noon.fade_start, "Fade starts"));

        let mid_fade = Schedule::at(&cfg, &at_min(noon.fade_start + 45)).unwrap();
        assert!(matches!(mid_fade.phase, Phase::Fading(t) if (t - 0.5).abs() < 1e-9));
        assert!((mid_fade.level - 0.23).abs() < 1e-9, "halfway = half the light");

        let night = Schedule::at(&cfg, &at_min(23 * 60)).unwrap();
        assert_eq!(night.phase, Phase::Night);
        assert_eq!(night.level, 0.0);
        assert_eq!(night.next.0, night.day_start);

        let mid_rise = Schedule::at(&cfg, &at_min(night.day_start + 45)).unwrap();
        assert!(matches!(mid_rise.phase, Phase::Rising(t) if (t - 0.5).abs() < 1e-9));
        assert!((mid_rise.level - 0.23).abs() < 1e-9, "halfway up = half the light");
        assert_eq!(mid_rise.next, (mid_rise.day_full, "Full day light"));
        assert_eq!(mid_rise.day_full, mid_rise.day_start + 90);
    }

    #[test]
    fn morning_rise_is_smooth_and_monotonic() {
        let cfg = london();
        let start = Schedule::at(&cfg, &at_min(3 * 60)).unwrap().day_start;
        let mut last = 0.0;
        for m in start..=start + cfg.fade_minutes {
            let l = Schedule::at(&cfg, &at_min(m)).unwrap().level;
            assert!(l + 1e-12 >= last && l - last < 0.01, "jump at {m}: {last} -> {l}");
            last = l;
        }
        assert_eq!(last, 0.46);
    }

    #[test]
    fn fade_is_smooth_and_monotonic() {
        let cfg = london();
        let start = Schedule::at(&cfg, &at_min(12 * 60)).unwrap().fade_start;
        let mut last = 0.46;
        for m in start..=start + cfg.fade_minutes {
            let l = Schedule::at(&cfg, &at_min(m)).unwrap().level;
            assert!(l <= last + 1e-12 && last - l < 0.01, "jump at {m}: {last} -> {l}");
            last = l;
        }
        assert_eq!(last, 0.0);
    }

    #[test]
    fn no_location_no_schedule() {
        assert!(Schedule::at(&Settings::default(), &at_min(600)).is_none());
    }

    #[test]
    fn autopilot_writes_until_the_monitor_matches_and_respects_pauses() {
        let cfg = london();
        let scale = |v: f64| ((v * 100.0).round() as u32, 50);
        let noon = Schedule::at(&cfg, &at_min(12 * 60)).unwrap();
        let mut p = Autopilot::default();
        assert_eq!(p.tick(&noon, scale, Some((100, 50))), Some((46, 50)));
        assert_eq!(p.tick(&noon, scale, Some((100, 50))), Some((46, 50)), "the write failed: ask again");
        assert_eq!(p.tick(&noon, scale, Some((46, 50))), None, "monitor matches");
        assert_eq!(p.tick(&noon, scale, Some((80, 50))), Some((46, 50)), "monitor reset itself: repair");

        p.pause(Some(&noon));
        assert_eq!(p.paused_until(), Some(noon.fade_start));
        let later = Schedule::at(&cfg, &at_min(13 * 60)).unwrap();
        assert_eq!(p.tick(&later, scale, Some((80, 50))), None, "still paused");

        let fading = Schedule::at(&cfg, &at_min(noon.fade_start + 1)).unwrap();
        assert!(p.tick(&fading, scale, Some((80, 50))).is_some(), "takes over at the next event");
        assert_eq!(p.paused_until(), None);

        p.pause(Some(&fading));
        p.resume();
        assert!(p.tick(&fading, scale, Some((80, 50))).is_some(), "resume re-applies at once");
    }
}
