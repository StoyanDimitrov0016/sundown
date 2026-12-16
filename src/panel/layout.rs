//! Where everything in the panel goes, and what is under the mouse.
//! Both pages are built from the same row stack and end at the same height,
//! so switching pages never changes the window size.

use crate::draw::{Stack, R};

/// The light presets under the slider: (label, light level).
pub const PRESETS: [(&str, f64); 5] = [("Min", 0.0), ("25%", 0.25), ("50%", 0.5), ("75%", 0.75), ("Max", 1.0)];

pub const WIDTH: f64 = 360.0;
pub const PAD: f64 = 16.0;
/// Room for a stepper's label ("Fade starts") before its buttons.
const STEPPER_LABEL: f64 = 92.0;
const SKY_HEIGHT: f64 = 122.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Main,
    Settings,
}

/// Things that react to the mouse.
#[derive(Clone, Copy, PartialEq)]
pub enum Hit {
    None,
    Light,
    Preset(usize),
    Auto,
    AutoLine,
    OpenSettings,
    Back,
    DayLevel,
    NightLevel,
    FadeStartMinus,
    FadeStartPlus,
    FadeLengthMinus,
    FadeLengthPlus,
    Autostart,
    Close,
    Exit,
}

impl Hit {
    pub fn is_slider(self) -> bool {
        matches!(self, Hit::Light | Hit::DayLevel | Hit::NightLevel)
    }
}

/// A full-width row with a title, a line under it and a switch on the right.
#[derive(Clone, Copy, Default)]
pub struct SwitchRow {
    pub row: R,
    pub title: R,
    pub sub: R,
    pub switch: R,
}

/// A slider: its label line, the visible track and the larger area that grabs the mouse.
#[derive(Clone, Copy, Default)]
pub struct Slider {
    pub label: R,
    pub track: R,
    pub grab: R,
}

/// A "label   [−] value [+]" row.
#[derive(Clone, Copy, Default)]
pub struct Stepper {
    pub label: R,
    pub minus: R,
    pub value: R,
    pub plus: R,
}

pub struct Main {
    pub sky: R,
    pub light: Slider,
    pub presets: [R; 5],
    pub divider: R,
    pub auto: SwitchRow,
    pub settings: R,
    /// Keyboard shortcuts, drawn as key caps along the bottom.
    pub shortcuts: R,
}

pub struct Settings {
    pub day: Slider,
    pub night: Slider,
    pub fade_start: Stepper,
    pub fade_length: Stepper,
    pub divider: R,
    pub autostart: SwitchRow,
    /// A problem with settings or shortcuts, if there is one.
    pub info: R,
    /// Stops the app entirely (the × only hides the panel).
    pub exit: R,
}

pub struct Layout {
    pub w: i32,
    pub h: i32,
    /// Scale: physical pixels per 96-dpi unit.
    pub s: f64,
    /// Title line, the same on both pages.
    pub header: R,
    /// "‹ Settings" click area.
    pub back: R,
    /// The × that hides the panel, top right on both pages.
    pub close: R,
    pub main: Main,
    pub settings: Settings,
}

fn slider(st: &mut Stack) -> Slider {
    let label = st.row(20.0);
    let grab = st.row(28.0);
    let inset = 10.0 * st.s;
    let track = R { x: grab.x + inset, y: grab.y + grab.h / 2.0 - 2.0 * st.s, w: grab.w - 2.0 * inset, h: 4.0 * st.s };
    Slider { label, track, grab: R { x: grab.x - PAD * st.s, w: grab.w + 2.0 * PAD * st.s, ..grab } }
}

fn switch_row(st: &mut Stack, x_text: f64) -> SwitchRow {
    let s = st.s;
    let r = st.row(52.0);
    let row = R { x: 6.0 * s, w: WIDTH * s - 12.0 * s, ..r };
    let switch = R { x: r.x + r.w - 40.0 * s, y: r.y + 16.0 * s, w: 40.0 * s, h: 20.0 * s };
    let text_w = switch.x - x_text - 12.0 * s;
    SwitchRow {
        row,
        title: R { x: x_text, y: r.y + 7.0 * s, w: text_w, h: 20.0 * s },
        sub: R { x: x_text, y: r.y + 27.0 * s, w: text_w, h: 18.0 * s },
        switch,
    }
}

fn stepper(st: &mut Stack) -> Stepper {
    let s = st.s;
    let row = st.row(32.0);
    let b = 28.0 * s;
    // label | − | value (all the room that's left) | +
    let label = R { w: STEPPER_LABEL * s, ..row };
    let minus = R { x: label.x + label.w, y: row.y + (row.h - b) / 2.0, w: b, h: b };
    let plus = R { x: row.x + row.w - b, ..minus };
    let value = R { x: minus.x + b, y: row.y, w: plus.x - minus.x - b, h: row.h };
    Stepper { label, minus, value, plus }
}

/// A clickable full-width row (hover background spans the panel).
fn menu_row(st: &mut Stack, h: f64) -> R {
    let r = st.row(h);
    R { x: 6.0 * st.s, w: WIDTH * st.s - 12.0 * st.s, ..r }
}

/// Main page; `extra` px go to the sky card.
fn main_page(s: f64, extra: f64) -> (Main, f64) {
    let mut st = Stack::new(PAD * s, (WIDTH - 2.0 * PAD) * s, 48.0, s);
    let mut sky = st.row(SKY_HEIGHT);
    sky.h += extra;
    st.y += extra;
    st.gap(18.0);
    let light = slider(&mut st);
    st.gap(6.0);
    let row = st.row(30.0);
    let gap = 6.0 * s;
    let pw = (row.w - 4.0 * gap) / 5.0;
    let presets = [0, 1, 2, 3, 4].map(|i| R { x: row.x + i as f64 * (pw + gap), w: pw, ..row });
    st.gap(16.0);
    let divider = R { x: 0.0, w: WIDTH * s, ..st.row(1.0) };
    st.gap(8.0);
    let auto = switch_row(&mut st, (PAD + 32.0) * s);
    st.gap(4.0);
    let settings = menu_row(&mut st, 40.0);
    st.gap(6.0);
    let shortcuts = st.row(26.0);
    st.gap(12.0);
    (Main { sky, light, presets, divider, auto, settings, shortcuts }, st.y)
}

/// Settings page; `extra` px are spread between its groups so it breathes
/// instead of leaving a gap at the bottom.
fn settings_page(s: f64, extra: f64) -> (Settings, f64) {
    let mut st = Stack::new(PAD * s, (WIDTH - 2.0 * PAD) * s, 48.0, s);
    let share = extra / 4.0;
    let day = slider(&mut st);
    st.gap(8.0);
    st.y += share;
    let night = slider(&mut st);
    st.gap(12.0);
    st.y += share;
    let fade_start = stepper(&mut st);
    st.gap(8.0);
    let fade_length = stepper(&mut st);
    st.gap(12.0);
    st.y += share;
    let divider = R { x: 0.0, w: WIDTH * s, ..st.row(1.0) };
    st.gap(8.0);
    let autostart = switch_row(&mut st, PAD * s);
    st.gap(6.0);
    let info = st.row(34.0); // two lines, for a problem message
    st.gap(6.0);
    st.y += share;
    let exit = menu_row(&mut st, 40.0);
    st.gap(8.0);
    (Settings { day, night, fade_start, fade_length, divider, autostart, info, exit }, st.y)
}

pub fn layout(dpi: u32) -> Layout {
    let s = dpi as f64 / 96.0;
    // Lay both pages out, then give the shorter one the difference.
    let (_, main_h) = main_page(s, 0.0);
    let (_, settings_h) = settings_page(s, 0.0);
    let h = main_h.max(settings_h);
    let (main, _) = main_page(s, h - main_h);
    let (settings, _) = settings_page(s, h - settings_h);
    let header = R { x: PAD * s, y: 12.0 * s, w: (WIDTH - 2.0 * PAD) * s, h: 28.0 * s };
    Layout {
        w: (WIDTH * s).round() as i32,
        h: h.ceil() as i32,
        s,
        header,
        back: R { x: 6.0 * s, y: header.y - 2.0 * s, w: 120.0 * s, h: header.h + 4.0 * s },
        close: R { x: (WIDTH - 8.0 - 32.0) * s, y: header.y - 2.0 * s, w: 32.0 * s, h: 32.0 * s },
        main,
        settings,
    }
}

impl Layout {
    pub fn hit(&self, page: Page, x: f64, y: f64) -> Hit {
        let m = &self.main;
        let st = &self.settings;
        let candidates: Vec<(R, Hit)> = match page {
            Page::Main => {
                let mut v = vec![(self.close, Hit::Close), (m.light.grab, Hit::Light)];
                v.extend(m.presets.iter().enumerate().map(|(i, r)| (*r, Hit::Preset(i))));
                v.extend([(m.auto.sub, Hit::AutoLine), (m.auto.row, Hit::Auto), (m.settings, Hit::OpenSettings)]);
                v
            }
            Page::Settings => vec![
                (self.close, Hit::Close),
                (self.back, Hit::Back),
                (st.day.grab, Hit::DayLevel),
                (st.night.grab, Hit::NightLevel),
                (st.fade_start.minus, Hit::FadeStartMinus),
                (st.fade_start.plus, Hit::FadeStartPlus),
                (st.fade_length.minus, Hit::FadeLengthMinus),
                (st.fade_length.plus, Hit::FadeLengthPlus),
                (st.autostart.row, Hit::Autostart),
                (st.exit, Hit::Exit),
            ],
        };
        candidates.into_iter().find(|(r, _)| r.has(x, y)).map_or(Hit::None, |(_, h)| h)
    }

    /// The slider track a slider hit drags along.
    pub fn track(&self, h: Hit) -> R {
        match h {
            Hit::DayLevel => self.settings.day.track,
            Hit::NightLevel => self.settings.night.track,
            _ => self.main.light.track,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_have_the_same_height_and_fill_it() {
        for dpi in [96, 120, 144, 192] {
            let s = dpi as f64 / 96.0;
            let l = layout(dpi);
            let (_, main_h) = main_page(s, l.h as f64 - main_page(s, 0.0).1);
            let (_, set_h) = settings_page(s, l.h as f64 - settings_page(s, 0.0).1);
            assert!((main_h - set_h).abs() < 1e-6, "dpi {dpi}: {main_h} vs {set_h}");
            assert!(l.h as f64 - main_h < 1.0, "no blank space at the bottom");
        }
    }

    #[test]
    fn rows_do_not_overlap_and_hits_land() {
        let l = layout(120);
        let m = &l.main;
        assert!(l.header.y + l.header.h <= m.sky.y);
        assert!(m.sky.y + m.sky.h <= m.light.label.y);
        assert!(m.presets[4].x + m.presets[4].w <= l.w as f64 - PAD * l.s + 0.5);
        let c = |r: R| (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let (x, y) = c(m.settings);
        assert!(l.hit(Page::Main, x, y) == Hit::OpenSettings);
        let (x, y) = c(l.settings.fade_length.plus);
        assert!(l.hit(Page::Settings, x, y) == Hit::FadeLengthPlus);
        let (x, y) = c(m.auto.sub);
        assert!(l.hit(Page::Main, x, y) == Hit::AutoLine);
        let (x, y) = c(l.close);
        assert!(l.hit(Page::Main, x, y) == Hit::Close && l.hit(Page::Settings, x, y) == Hit::Close);
        assert!(l.close.x >= l.back.x + l.back.w, "close and back don't overlap");
    }
}
