//! Drawing the panel's two pages from a [`View`] and a [`Layout`].

use windows_sys::Win32::Graphics::Gdi::{DrawTextW, SelectObject, SetTextColor, DT_CALCRECT, DT_CENTER, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_WORDBREAK, HDC, HFONT};

use super::layout::{Hit, Layout, Page, Slider, SwitchRow, PRESETS};
use crate::app::{LineAction, Sky, Timing, View};
use crate::draw::*;
use crate::icon::MenuIcon;

/// Transient UI state that affects drawing.
pub struct Ui {
    pub page: Page,
    pub hover: Hit,
    /// The slider being dragged and its live value.
    pub drag: Option<(Hit, f64)>,
    /// 0..1 progress of the opening glide of the sun/moon.
    pub glide: f64,
}

impl Ui {
    fn value(&self, h: Hit, stored: Option<f64>) -> Option<f64> {
        self.drag.filter(|d| d.0 == h).map(|d| d.1).or(stored)
    }
    fn active(&self, h: Hit) -> bool {
        self.hover == h || self.drag.is_some_and(|d| d.0 == h)
    }
}

pub unsafe fn page(f: &mut Frame, fonts: &Fonts, l: &Layout, v: &View, ui: &Ui) {
    f.canvas().fill(pal().bg);
    match ui.page {
        Page::Main => main(f, fonts, l, v, ui),
        Page::Settings => settings(f, fonts, l, v, ui),
    }
}

/// The × at the top right of both pages.
fn close_button(c: &mut Canvas, l: &Layout, ui: &Ui) {
    let s = l.s;
    if ui.hover == Hit::Close {
        c.rrect(l.close, 6.0 * s, pal().card);
    }
    let z = (18.0 * s).round();
    c.icon(MenuIcon::Close, l.close.x + (l.close.w - z) / 2.0, l.close.y + (l.close.h - z) / 2.0, z);
}

fn icon_box(row: R, s: f64) -> (f64, f64, f64) {
    let size = (20.0 * s).round();
    (16.0 * s, row.y + (row.h - size) / 2.0, size)
}

unsafe fn main(f: &mut Frame, fonts: &Fonts, l: &Layout, v: &View, ui: &Ui) {
    let (s, m) = (l.s, &l.main);
    let light = ui.value(Hit::Light, v.light);
    {
        let mut c = f.canvas();
        match &v.sky {
            Some(k) => sky(&mut c, m.sky, k, ui.glide, s),
            None => c.rrect(m.sky, 10.0 * s, pal().card),
        }
        if let Some(x) = light {
            c.slider(m.light.track, x, s, ui.active(Hit::Light));
        }
        for (i, r) in m.presets.iter().enumerate() {
            let near = light.is_some_and(|x| (x - PRESETS[i].1).abs() < 0.02);
            let bg = if near { pal().selected } else if ui.hover == Hit::Preset(i) { pal().card_hover } else { pal().card };
            c.rrect(*r, 6.0 * s, bg);
        }
        c.rrect(m.divider, 0.0, pal().line);
        if matches!(ui.hover, Hit::Auto | Hit::AutoLine) {
            c.rrect(m.auto.row, 6.0 * s, pal().card);
        }
        let (x, y, z) = icon_box(m.auto.row, s);
        c.icon(MenuIcon::Auto, x, y, z);
        c.toggle(m.auto.switch, v.auto, s);
        if ui.hover == Hit::OpenSettings {
            c.rrect(m.settings, 6.0 * s, pal().card);
        }
        let (x, y, z) = icon_box(m.settings, s);
        c.icon(MenuIcon::Settings, x, y, z);
        let cz = (16.0 * s).round();
        c.icon(MenuIcon::ChevronRight, m.settings.x + m.settings.w - cz - 8.0 * s, m.settings.y + (m.settings.h - cz) / 2.0, cz);
        close_button(&mut c, l, ui);
    }
    let dc = f.dc;
    text(dc, fonts.title, "Sundown", l.header, pal().text, DT_LEFT);
    match &v.sky {
        Some(k) => {
            let inner = R { x: m.sky.x + 12.0 * s, w: m.sky.w - 24.0 * s, ..m.sky };
            text(dc, fonts.body, &k.caption, R { y: m.sky.y + 8.0 * s, h: 20.0 * s, ..inner }, SKY_TEXT, DT_LEFT);
            let times = R { y: m.sky.y + m.sky.h - 24.0 * s, h: 20.0 * s, ..inner };
            text(dc, fonts.small, &k.left, times, SKY_SUBTEXT, DT_LEFT);
            text(dc, fonts.small, &k.right, times, SKY_SUBTEXT, DT_RIGHT);
        }
        None => text(dc, fonts.small, "Waiting for your location…", m.sky, pal().subtext, DT_CENTER),
    }
    let pct = light.map_or("monitor not found".into(), |x| format!("{}%", (x * 100.0).round()));
    slider_label(dc, fonts, m.light, "Light", &pct);
    for (i, r) in m.presets.iter().enumerate() {
        text(dc, fonts.small, PRESETS[i].0, *r, pal().text, DT_CENTER);
    }
    let (line, colour) = match v.line_action {
        LineAction::None => (v.auto_line.clone(), pal().subtext),
        _ => (format!("{} ›", v.auto_line), pal().accent),
    };
    switch_text(dc, fonts, m.auto, "Switch automatically", &line, colour);
    let (x, _, z) = icon_box(m.settings, s);
    text(dc, fonts.body, "Settings", R { x: x + z + 12.0 * s, ..m.settings }, pal().text, DT_LEFT);
    match &v.problem {
        Some(p) => problem_island(f, fonts, m.island, p, ui.hover == Hit::Problem, s),
        None => shortcut_footer(f, fonts, m.shortcuts, &v.shortcut_keys, s),
    }
}

/// One piece of the shortcut footer.
enum Part<'a> {
    Key(&'a str),
    WinKey,
    Arrow(bool),
    Label(&'a str),
    Space,
}

/// "[Ctrl] [Alt] [⊞] + [↑] [↓] light · [A] auto".
fn footer_parts(keys: &[String]) -> Vec<Part<'_>> {
    let mut parts: Vec<Part> = keys.iter().map(|k| if k == "Win" { Part::WinKey } else { Part::Key(k) }).collect();
    parts.extend([Part::Label("+"), Part::Arrow(true), Part::Arrow(false), Part::Label("light"), Part::Space,
                  Part::Key("A"), Part::Label("auto")]);
    parts
}

const FOOTER_GAP: f64 = 5.0;
const CAP: f64 = 22.0;

/// Width of each part, in pixels.
unsafe fn footer_widths(dc: HDC, fonts: &Fonts, parts: &[Part], s: f64) -> Vec<f64> {
    parts.iter().map(|p| match p {
        Part::Key(t) => text_width(dc, fonts.small, t) + 14.0 * s,
        Part::WinKey | Part::Arrow(_) => CAP * s,
        Part::Label(t) => text_width(dc, fonts.small, t),
        Part::Space => 10.0 * s,
    }).collect()
}

fn footer_total(widths: &[f64], s: f64) -> f64 {
    widths.iter().sum::<f64>() + FOOTER_GAP * s * (widths.len().max(1) - 1) as f64
}

/// A problem as a small floating card; clicking it opens the diagnostic report.
unsafe fn problem_island(f: &mut Frame, fonts: &Fonts, r: R, message: &str, hover: bool, s: f64) {
    let cz = (16.0 * s).round();
    {
        let mut c = f.canvas();
        c.rrect(r, 10.0 * s, pal().accent);
        c.rrect(r.inset(s.max(1.0)), 9.0 * s, if hover { pal().card_hover } else { pal().card });
        c.icon(MenuIcon::ChevronRight, r.x + r.w - cz - 8.0 * s, r.y + (r.h - cz) / 2.0, cz);
    }
    // Centre the one or two lines vertically.
    let body = R { x: r.x + 12.0 * s, y: r.y, w: r.w - cz - 28.0 * s, h: r.h };
    let h = wrapped_height(f.dc, fonts.small, message, body.w);
    wrapped_text(f.dc, fonts.small, message, R { y: r.y + ((r.h - h) / 2.0).max(0.0), h, ..body }, pal().text);
}

/// The shortcuts as key caps, centred in `r`.
unsafe fn shortcut_footer(f: &mut Frame, fonts: &Fonts, r: R, keys: &[String], s: f64) {
    let dc = f.dc;
    if keys.is_empty() {
        text(dc, fonts.small, "Keyboard shortcuts are off", r, pal().subtext, DT_CENTER);
        return;
    }
    let parts = footer_parts(keys);
    let widths = footer_widths(dc, fonts, &parts, s);
    let cap_h = CAP * s;
    let y = r.y + (r.h - cap_h) / 2.0;
    let mut boxes = Vec::new();
    let mut x = r.x + (r.w - footer_total(&widths, s)) / 2.0;
    for w in &widths {
        boxes.push(R { x: x.round(), y: y.round(), w: w.round(), h: cap_h.round() });
        x += w + FOOTER_GAP * s;
    }
    {
        let mut c = f.canvas();
        for (p, b) in parts.iter().zip(&boxes) {
            if matches!(p, Part::Key(_) | Part::WinKey | Part::Arrow(_)) {
                c.rrect(*b, 5.0 * s, pal().key_border);
                c.rrect(b.inset(s.max(1.0)), 4.0 * s, pal().key_fill);
            }
            match p {
                Part::WinKey => {
                    // the Windows key's four-pane glyph
                    let (q, g) = (4.5 * s, 1.2 * s);
                    let (ox, oy) = (b.x + (b.w - 2.0 * q - g) / 2.0, b.y + (b.h - 2.0 * q - g) / 2.0);
                    for (i, j) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                        c.rrect(R { x: ox + i * (q + g), y: oy + j * (q + g), w: q, h: q }, 0.6 * s, pal().key_glyph);
                    }
                }
                Part::Arrow(up) => {
                    let z = (14.0 * s).round();
                    c.icon(if *up { MenuIcon::ArrowUp } else { MenuIcon::ArrowDown }, b.x + (b.w - z) / 2.0, b.y + (b.h - z) / 2.0, z);
                }
                _ => {}
            }
        }
    }
    for (p, b) in parts.iter().zip(&boxes) {
        match p {
            Part::Key(t) => text(dc, fonts.small, t, *b, pal().text, DT_CENTER),
            Part::Label(t) => text(dc, fonts.small, t, R { w: b.w + 2.0, ..*b }, pal().subtext, DT_LEFT),
            _ => {}
        }
    }
}

unsafe fn settings(f: &mut Frame, fonts: &Fonts, l: &Layout, v: &View, ui: &Ui) {
    let (s, st) = (l.s, &l.settings);
    let day = ui.value(Hit::DayLevel, Some(v.day_level)).unwrap_or(0.0);
    let night = ui.value(Hit::NightLevel, Some(v.night_level)).unwrap_or(0.0);
    let sections = [(st.day, MenuIcon::Day, "DAY", day, Hit::DayLevel), (st.night, MenuIcon::Night, "NIGHT", night, Hit::NightLevel)];
    let header_text = R { x: l.header.x + 22.0 * s, ..l.header };
    let iz = (14.0 * s).round();
    {
        let mut c = f.canvas();
        if ui.hover == Hit::Back {
            c.rrect(l.back, 6.0 * s, pal().card);
        }
        let cz = (16.0 * s).round();
        c.icon(MenuIcon::ChevronLeft, l.header.x - 2.0 * s, l.header.y + (l.header.h - cz) / 2.0, cz);
        for (sec, icon, _, value, hit) in &sections {
            c.icon(*icon, sec.light.label.x, sec.light.label.y + (sec.light.label.h - iz) / 2.0, iz);
            c.slider(sec.light.track, *value, s, ui.active(*hit));
        }
        for (t, row) in st.steppers() {
            let bg = |sign| if ui.hover == Hit::Step(t, sign) { pal().card_hover } else { pal().card };
            c.rrect(row.minus, 6.0 * s, bg(-1));
            c.rrect(row.plus, 6.0 * s, bg(1));
        }
        c.rrect(st.divider, 0.0, pal().line);
        if ui.hover == Hit::Autostart {
            c.rrect(st.autostart.row, 6.0 * s, pal().card);
        }
        c.toggle(st.autostart.switch, v.autostart, s);
        if ui.hover == Hit::Exit {
            c.rrect(st.exit, 6.0 * s, pal().card);
        }
        let (x, y, z) = icon_box(st.exit, s);
        c.icon(MenuIcon::Exit, x, y, z);
        close_button(&mut c, l, ui);
    }
    let dc = f.dc;
    text(dc, fonts.title, "Settings", header_text, pal().text, DT_LEFT);
    for (sec, _, title, value, _) in &sections {
        let label = sec.light.label;
        text(dc, fonts.small, title, R { x: label.x + iz + 8.0 * s, ..label }, pal().subtext, DT_LEFT);
        text(dc, fonts.body, &format!("{}%", (value * 100.0).round()), label, pal().subtext, DT_RIGHT);
    }
    for (i, (t, row)) in st.steppers().into_iter().enumerate() {
        text(dc, fonts.body, stepper_label(t), row.label, pal().text, DT_LEFT);
        text(dc, fonts.small, &t.text(v.timings[i]), row.value, pal().subtext, DT_CENTER);
        text(dc, fonts.body, "−", row.minus, pal().text, DT_CENTER);
        text(dc, fonts.body, "+", row.plus, pal().text, DT_CENTER);
    }
    switch_text(dc, fonts, st.autostart, "Open when Windows starts", "So the fades still work after a restart", pal().subtext);
    // Quieter than the other rows: stopping the app is the rare action.
    let (x, _, z) = icon_box(st.exit, s);
    text(dc, fonts.body, "Exit Sundown", R { x: x + z + 12.0 * s, ..st.exit }, pal().subtext, DT_LEFT);
}

fn stepper_label(t: Timing) -> &'static str {
    match t {
        Timing::RiseStart => "Brightens",
        Timing::FadeStart => "Dims",
        Timing::RiseLength | Timing::FadeLength => "Takes",
    }
}

unsafe fn slider_label(dc: HDC, fonts: &Fonts, sl: Slider, name: &str, value: &str) {
    text(dc, fonts.body, name, sl.label, pal().text, DT_LEFT);
    text(dc, fonts.body, value, sl.label, pal().subtext, DT_RIGHT);
}

unsafe fn switch_text(dc: HDC, fonts: &Fonts, r: SwitchRow, title: &str, sub: &str, colour: u32) {
    text(dc, fonts.body, title, r.title, pal().text, DT_LEFT);
    text(dc, fonts.small, sub, r.sub, colour, DT_LEFT);
}

/// Text that may take two lines (problem messages).
unsafe fn wrapped_text(dc: HDC, font: HFONT, s: &str, r: R, rgb: u32) {
    SelectObject(dc, font as _);
    SetTextColor(dc, colorref(rgb));
    let mut rc = r.rect();
    let w: Vec<u16> = s.encode_utf16().collect();
    DrawTextW(dc, w.as_ptr(), w.len() as i32, &mut rc, DT_LEFT | DT_WORDBREAK | DT_NOPREFIX);
}

/// Height of `s` wrapped to `w` px.
unsafe fn wrapped_height(dc: HDC, font: HFONT, s: &str, w: f64) -> f64 {
    SelectObject(dc, font as _);
    let mut rc = R { x: 0.0, y: 0.0, w, h: 0.0 }.rect();
    let t: Vec<u16> = s.encode_utf16().collect();
    DrawTextW(dc, t.as_ptr(), t.len() as i32, &mut rc, DT_LEFT | DT_WORDBREAK | DT_NOPREFIX | DT_CALCRECT);
    (rc.bottom - rc.top) as f64
}

/// The sky card: gradient, stars at night, horizon, the arc and the sun or moon on it.
fn sky(c: &mut Canvas, card: R, k: &Sky, glide: f64, s: f64) {
    let horizon = card.y + card.h - 28.0 * s;
    // The arc is a segment of one large circle through both horizon ends;
    // its top stays below the caption line.
    let half = card.w / 2.0 - 26.0 * s;
    // Keep the arc's shape however tall the card is: at most this flat a dome.
    let rise = (card.h - 28.0 * s - 40.0 * s).min(half * 0.45);
    let radius = (half * half + rise * rise) / (2.0 * rise);
    let (cx, cy) = (card.x + card.w / 2.0, horizon - rise + radius);
    let span = (half / radius).asin();
    let arc = |u: f64| {
        let a = -span + 2.0 * span * u;
        (cx + radius * a.sin(), cy - radius * a.cos())
    };
    let (top, bottom, trail) = if k.day { (0x30506F, 0x2A313B, 0xFFC94A) } else { (0x141A30, 0x25283A, 0xC3CFFF) };
    c.rrect_grad(card, 10.0 * s, top, bottom);
    if !k.day {
        for (fx, fy, r) in [(0.12, 0.18, 1.0), (0.27, 0.42, 0.8), (0.41, 0.12, 1.1), (0.58, 0.30, 0.8),
                            (0.73, 0.16, 1.0), (0.88, 0.38, 0.9), (0.93, 0.10, 0.7), (0.06, 0.50, 0.7)] {
            c.dot(card.x + card.w * fx, card.y + 30.0 * s + (horizon - card.y - 30.0 * s) * fy, r * s, 0xFFFFFF, 0.55);
        }
    }
    c.rrect(R { x: card.x + 12.0 * s, y: horizon, w: card.w - 24.0 * s, h: s.max(1.0) }, 0.0, 0x5C5F66);
    let t = k.t * glide;
    let n = 320;
    for i in 0..=n {
        let u = i as f64 / n as f64;
        let (x, y) = arc(u);
        if u <= t { c.dot(x, y, 1.3 * s, trail, 0.95) } else { c.dot(x, y, 1.0 * s, 0x6A6E78, 0.6) }
    }
    for &u in &k.marks {
        let (x, y) = arc(u);
        c.dot(x, y, 3.0 * s, if u <= t { trail } else { 0x8A8E98 }, 1.0);
    }
    let (bx, by) = arc(t);
    c.dot(bx, by, 15.0 * s, trail, 0.16);
    c.dot(bx, by, 11.0 * s, trail, 0.12);
    let sz = (22.0 * s).round();
    c.icon(if k.day { MenuIcon::Day } else { MenuIcon::Night }, bx - sz / 2.0, by - sz / 2.0, sz);
}

#[cfg(test)]
mod tests {
    //! Nothing in the panel may be cut off or shortened with "…": every text
    //! is measured here with the real fonts at its longest possible value.

    use super::super::layout::{layout, Layout};
    use super::*;
    use crate::app::AutoLine;
    use windows_sys::Win32::Graphics::Gdi::{CreateCompatibleDC, DeleteDC};

    struct Check<'a> {
        dc: HDC,
        l: &'a Layout,
        dpi: u32,
        problems: Vec<String>,
    }

    impl Check<'_> {
        /// `texts` side by side (left and right aligned) must fit in `room` with a gap.
        fn fit(&mut self, font: HFONT, texts: &[&str], room: R) {
            let gap = if texts.len() > 1 { 16.0 * self.l.s } else { 0.0 };
            let need: f64 = texts.iter().map(|t| unsafe { text_width(self.dc, font, t) }).sum::<f64>() + gap;
            if need > room.w {
                self.problems.push(format!("{} dpi: {:?} needs {need:.0}px, has {:.0}px", self.dpi, texts, room.w));
            }
        }
    }

    #[test]
    fn every_text_fits_at_its_longest() {
        let keys_sets: [&[&str]; 2] = [&["Ctrl", "Alt", "Win"], &["Ctrl", "Alt", "Shift", "Win"]];
        let mut problems = Vec::new();
        for dpi in [96, 120, 144, 168, 192] {
            let l = layout(dpi);
            let s = l.s;
            let fonts = unsafe { Fonts::new(s) };
            let dc = unsafe { CreateCompatibleDC(std::ptr::null_mut()) };
            let mut c = Check { dc, l: &l, dpi, problems: Vec::new() };
            let (m, st) = (&l.main, &l.settings);

            c.fit(fonts.title, &["Sundown"], R { w: l.close.x - l.header.x, ..l.header });
            c.fit(fonts.title, &["Settings"], R { w: l.header.w - 22.0 * s, ..l.header });
            let inner = R { w: m.sky.w - 24.0 * s, ..m.sky };
            for k in ["Sunrise", "Sunset"] {
                c.fit(fonts.body, &[&format!("{k} in {}", crate::sun::span(23 * 60 + 59))], inner);
            }
            c.fit(fonts.small, &["Sunrise 23:58", "Sunset 23:58"], inner);
            c.fit(fonts.body, &["Light", "100%"], m.light.label);
            c.fit(fonts.body, &["Light", "monitor not found"], m.light.label);
            for (r, (t, _)) in m.presets.iter().zip(PRESETS) {
                c.fit(fonts.small, &[t], R { w: r.w - 8.0 * s, ..*r });
            }
            c.fit(fonts.body, &["Switch automatically"], m.auto.title);
            for line in AutoLine::all() {
                let t = if line.action() == LineAction::None { line.text() } else { format!("{} ›", line.text()) };
                c.fit(fonts.small, &[&t], m.auto.sub);
            }
            let settings_text = R { w: m.settings.w - (16.0 + 20.0 + 12.0 + 32.0) * s, ..m.settings };
            c.fit(fonts.body, &["Settings"], settings_text);
            // A problem replaces the shortcut hints with an island of one or two lines.
            let body_w = m.island.w - (16.0 + 28.0) * s;
            for message in crate::problems::examples().iter().filter_map(|p| p.message()) {
                let h = unsafe { wrapped_height(dc, fonts.small, &message, body_w) };
                if h > m.island.h {
                    c.problems.push(format!("{dpi} dpi: problem {message:?} needs {h:.0}px, has {:.0}px", m.island.h));
                }
            }
            for keys in keys_sets {
                let keys: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
                let w = unsafe { footer_total(&footer_widths(dc, &fonts, &footer_parts(&keys), s), s) };
                if w > m.shortcuts.w {
                    c.problems.push(format!("{dpi} dpi: shortcut footer {keys:?} needs {w:.0}px, has {:.0}px", m.shortcuts.w));
                }
            }

            c.fit(fonts.body, &["NIGHT", "100%"], R { w: st.night.light.label.w - 22.0 * s, ..st.night.light.label });
            for (t, row) in st.steppers() {
                c.fit(fonts.body, &[stepper_label(t)], row.label);
                for min in t.values() {
                    c.fit(fonts.small, &[&t.text(min)], row.value);
                }
            }
            c.fit(fonts.body, &["Open when Windows starts"], st.autostart.title);
            c.fit(fonts.small, &["So the fades still work after a restart"], st.autostart.sub);
            c.fit(fonts.body, &["Exit Sundown"], R { w: st.exit.w - 48.0 * s, ..st.exit });

            unsafe { DeleteDC(dc) };
            problems.extend(c.problems);
        }
        assert!(problems.is_empty(), "texts that would be cut off:\n{}", problems.join("\n"));
    }
}
