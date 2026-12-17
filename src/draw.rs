//! Shared drawing for the panel and the hotkey popup: anti-aliased shapes with
//! tiny-skia into a 32-bit bitmap, text with GDI on top.

use std::mem::{size_of, zeroed};
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND,
};
use windows_sys::Win32::Graphics::Gdi::*;

use resvg::tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Paint, Path, PathBuilder, Pixmap, Point, Rect, SpreadMode, Transform,
};

use crate::icon::{self, MenuIcon};
use crate::platform::shell::wide;

/// The app's colours (0xRRGGBB). The sky card keeps its own night-sky colours
/// in both themes.
pub struct Palette {
    pub dark: bool,
    pub bg: u32,
    pub card: u32,
    pub card_hover: u32,
    pub line: u32,
    pub text: u32,
    pub subtext: u32,
    pub accent: u32,
    /// The preset button closest to the current light.
    pub selected: u32,
    pub knob_ring: u32,
    pub off_track: u32,
    pub off_knob: u32,
    pub key_border: u32,
    pub key_fill: u32,
    pub key_glyph: u32,
}

/// Close to Windows 11's dark flyouts.
pub const DARK: Palette = Palette {
    dark: true,
    bg: 0x202020,
    card: 0x2D2D2D,
    card_hover: 0x383838,
    line: 0x3A3A3A,
    text: 0xFFFFFF,
    subtext: 0xA8A8A8,
    accent: 0xF5B342,
    selected: 0x4A3F2A,
    knob_ring: 0x454545,
    off_track: 0x9A9A9A,
    off_knob: 0xCFCFCF,
    key_border: 0x4A4A4A,
    key_fill: 0x2A2A2A,
    key_glyph: 0xDADADA,
};

/// Close to Windows 11's light flyouts.
pub const LIGHT: Palette = Palette {
    dark: false,
    bg: 0xF7F7F7,
    card: 0xE9E9E9,
    card_hover: 0xDEDEDE,
    line: 0xDCDCDC,
    text: 0x1B1B1B,
    subtext: 0x606060,
    accent: 0xE8A317,
    selected: 0xF7E2B5,
    knob_ring: 0xD2D2D2,
    off_track: 0x7A7A7A,
    off_knob: 0x5C5C5C,
    key_border: 0xC2C2C2,
    key_fill: 0xFFFFFF,
    key_glyph: 0x404040,
};

/// The palette for the Windows app theme (Settings > Personalization > Colors).
pub fn pal() -> &'static Palette {
    if crate::platform::theme::light() { &LIGHT } else { &DARK }
}

/// Text on the sky card, which is dark in both themes.
pub const SKY_TEXT: u32 = 0xFFFFFF;
pub const SKY_SUBTEXT: u32 = 0xB4B8C0;

#[derive(Clone, Copy, Default)]
pub struct R {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl R {
    pub fn has(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
    pub fn rect(&self) -> RECT {
        RECT { left: self.x as i32, top: self.y as i32, right: (self.x + self.w) as i32, bottom: (self.y + self.h) as i32 }
    }
    pub fn inset(&self, d: f64) -> R {
        R { x: self.x + d, y: self.y + d, w: self.w - 2.0 * d, h: self.h - 2.0 * d }
    }
}

pub fn colorref(rgb: u32) -> u32 {
    ((rgb & 0xFF) << 16) | (rgb & 0xFF00) | ((rgb >> 16) & 0xFF)
}

/// Dark title bar colours, rounded corners and a subtle border for our popups.
pub unsafe fn style_popup(hwnd: HWND) {
    let on: i32 = pal().dark as i32;
    DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, &on as *const _ as _, 4);
    let round = DWMWCP_ROUND;
    DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &round as *const _ as _, 4);
    let border: u32 = colorref(pal().line);
    DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR as u32, &border as *const _ as _, 4);
}

/// Lays rows out top to bottom: each row takes the full width at the current
/// position and moves the cursor down. Sizes are in 96-dpi units.
pub struct Stack {
    pub x: f64,
    pub w: f64,
    pub y: f64,
    pub s: f64,
}

impl Stack {
    pub fn new(x: f64, w: f64, top: f64, s: f64) -> Stack {
        Stack { x, w, y: top * s, s }
    }
    pub fn row(&mut self, h: f64) -> R {
        let r = R { x: self.x, y: self.y, w: self.w, h: h * self.s };
        self.y += h * self.s;
        r
    }
    pub fn gap(&mut self, h: f64) {
        self.y += h * self.s;
    }
}

/// Shapes for one stretch of painting, drawn with tiny-skia. It works on a
/// copy of the frame (tiny-skia wants RGBA, GDI's bitmap is BGRA) that goes
/// back into the frame when the canvas is dropped, before GDI draws text.
pub struct Canvas<'a> {
    frame: &'a mut [u32],
    px: Pixmap,
}

fn color(rgb: u32, alpha: f64) -> Color {
    Color::from_rgba8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn solid(rgb: u32, alpha: f64) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(color(rgb, alpha));
    p
}

/// A rounded rectangle; corners are circular arcs drawn as cubic curves.
fn rrect_path(r: R, rad: f64) -> Option<Path> {
    let (x, y, w, h) = (r.x as f32, r.y as f32, r.w as f32, r.h as f32);
    let rad = (rad as f32).min(w / 2.0).min(h / 2.0).max(0.0);
    if rad == 0.0 {
        return Some(PathBuilder::from_rect(Rect::from_xywh(x, y, w, h)?));
    }
    let k = rad * (1.0 - 0.552_284_8); // where the curve's handles sit
    let (x1, y1) = (x + w, y + h);
    let mut b = PathBuilder::new();
    b.move_to(x + rad, y);
    b.line_to(x1 - rad, y);
    b.cubic_to(x1 - k, y, x1, y + k, x1, y + rad);
    b.line_to(x1, y1 - rad);
    b.cubic_to(x1, y1 - k, x1 - k, y1, x1 - rad, y1);
    b.line_to(x + rad, y1);
    b.cubic_to(x + k, y1, x, y1 - k, x, y1 - rad);
    b.line_to(x, y + rad);
    b.cubic_to(x, y + k, x + k, y, x + rad, y);
    b.close();
    b.finish()
}

impl Canvas<'_> {
    fn fill_path(&mut self, path: Option<Path>, paint: &Paint) {
        if let Some(path) = path {
            self.px.fill_path(&path, paint, FillRule::Winding, Transform::identity(), None);
        }
    }

    pub fn fill(&mut self, rgb: u32) {
        self.px.fill(color(rgb, 1.0));
    }

    /// Anti-aliased rounded rectangle.
    pub fn rrect(&mut self, r: R, rad: f64, rgb: u32) {
        self.fill_path(rrect_path(r, rad), &solid(rgb, 1.0));
    }

    /// Rounded rectangle filled with a vertical gradient.
    pub fn rrect_grad(&mut self, r: R, rad: f64, top: u32, bottom: u32) {
        let (from, to) = (Point::from_xy(0.0, r.y as f32), Point::from_xy(0.0, (r.y + r.h) as f32));
        let stops = vec![GradientStop::new(0.0, color(top, 1.0)), GradientStop::new(1.0, color(bottom, 1.0))];
        let Some(shader) = LinearGradient::new(from, to, stops, SpreadMode::Pad, Transform::identity()) else { return };
        let paint = Paint { shader, ..Paint::default() };
        self.fill_path(rrect_path(r, rad), &paint);
    }

    pub fn dot(&mut self, cx: f64, cy: f64, r: f64, rgb: u32, alpha: f64) {
        self.fill_path(PathBuilder::from_circle(cx as f32, cy as f32, r as f32), &solid(rgb, alpha));
    }

    /// A `size`-px icon with its top-left corner at (x, y), on whole pixels so it stays crisp.
    pub fn icon(&mut self, kind: MenuIcon, x: f64, y: f64, size: f64) {
        icon::draw(&mut self.px.as_mut(), kind, x.trunc() as f32, y.trunc() as f32, size.round() as f32);
    }

    /// A horizontal slider: track, filled part and knob. `v` is 0..=1.
    pub fn slider(&mut self, track: R, v: f64, s: f64, active: bool) {
        let p = pal();
        self.rrect(track, track.h / 2.0, p.line);
        self.rrect(R { w: (track.w * v).max(track.h), ..track }, track.h / 2.0, p.accent);
        let (kx, ky) = (track.x + track.w * v, track.y + track.h / 2.0);
        let big = if active { 11.0 } else { 10.0 };
        self.dot(kx, ky, big * s, p.knob_ring, 1.0);
        self.dot(kx, ky, (big - 4.0) * s, p.accent, 1.0);
    }

    /// An on/off switch.
    pub fn toggle(&mut self, t: R, on: bool, s: f64) {
        let p = pal();
        if on {
            self.rrect(t, t.h / 2.0, p.accent);
            self.dot(t.x + t.w - t.h / 2.0, t.y + t.h / 2.0, 6.0 * s, p.bg, 1.0);
        } else {
            self.rrect(t, t.h / 2.0, p.off_track);
            self.rrect(t.inset(s), t.h / 2.0 - s, p.bg);
            self.dot(t.x + t.h / 2.0, t.y + t.h / 2.0, 5.0 * s, p.off_knob, 1.0);
        }
    }
}

impl Drop for Canvas<'_> {
    fn drop(&mut self) {
        // Opaque pixels, so premultiplied = straight. RGBA -> GDI's BGRx.
        for (d, p) in self.frame.iter_mut().zip(self.px.pixels()) {
            *d = (p.red() as u32) << 16 | (p.green() as u32) << 8 | p.blue() as u32;
        }
    }
}

/// An off-screen 32-bit bitmap for one frame.
pub struct Frame {
    pub dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    pub bits: *mut u32,
    pub w: i32,
    pub h: i32,
}

impl Frame {
    pub unsafe fn new(hdc: HDC, w: i32, h: i32) -> Frame {
        let mut bi: BITMAPINFO = zeroed();
        bi.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..zeroed()
        };
        let mut bits: *mut core::ffi::c_void = null_mut();
        let bmp = CreateDIBSection(hdc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let dc = CreateCompatibleDC(hdc);
        let old = SelectObject(dc, bmp as _);
        SetBkMode(dc, TRANSPARENT as i32);
        Frame { dc, bmp, old, bits: bits as *mut u32, w, h }
    }

    pub unsafe fn canvas(&mut self) -> Canvas<'_> {
        let frame = std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize);
        let mut px = Pixmap::new(self.w.max(1) as u32, self.h.max(1) as u32).expect("panel-sized pixmap");
        // GDI's BGRx -> RGBA; GDI text leaves the x byte at 0, so set it opaque.
        for (p, &d) in px.data_mut().as_chunks_mut::<4>().0.iter_mut().zip(frame.iter()) {
            p.copy_from_slice(&[(d >> 16) as u8, (d >> 8) as u8, d as u8, 255]);
        }
        Canvas { frame, px }
    }

    pub unsafe fn present(self, hdc: HDC) {
        BitBlt(hdc, 0, 0, self.w, self.h, self.dc, 0, 0, SRCCOPY);
        SelectObject(self.dc, self.old);
        DeleteObject(self.bmp as _);
        DeleteDC(self.dc);
    }
}

pub struct Fonts {
    pub title: HFONT,
    pub body: HFONT,
    pub small: HFONT,
}

impl Fonts {
    pub unsafe fn new(s: f64) -> Fonts {
        // Segoe UI Variable is the Windows 11 UI font (Display for titles, Text for the rest).
        let f = |face: &str, px: f64, weight: u32| {
            CreateFontW(
                -(px.round() as i32), 0, 0, 0, weight as i32, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0,
                CLEARTYPE_QUALITY as u32, 0, wide(face).as_ptr(),
            )
        };
        Fonts {
            title: f("Segoe UI Variable Display", 16.0 * s, FW_SEMIBOLD),
            body: f("Segoe UI Variable Text", 14.0 * s, 400),
            small: f("Segoe UI Variable Text", 12.5 * s, 400),
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        unsafe {
            for f in [self.title, self.body, self.small] {
                DeleteObject(f as _);
            }
        }
    }
}

/// Width of `s` in pixels in `font`.
pub unsafe fn text_width(hdc: HDC, font: HFONT, s: &str) -> f64 {
    SelectObject(hdc, font as _);
    let w: Vec<u16> = s.encode_utf16().collect();
    let mut size = windows_sys::Win32::Foundation::SIZE { cx: 0, cy: 0 };
    GetTextExtentPoint32W(hdc, w.as_ptr(), w.len() as i32, &mut size);
    size.cx as f64
}

pub unsafe fn text(hdc: HDC, font: HFONT, s: &str, r: R, rgb: u32, flags: u32) {
    SelectObject(hdc, font as _);
    SetTextColor(hdc, colorref(rgb));
    let mut rc = r.rect();
    let w: Vec<u16> = s.encode_utf16().collect();
    DrawTextW(hdc, w.as_ptr(), w.len() as i32, &mut rc, flags | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
}
