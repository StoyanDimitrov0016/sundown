//! Shared drawing for the panel and the hotkey popup: anti-aliased shapes in
//! software into a 32-bit bitmap, text with GDI on top.

use std::mem::{size_of, zeroed};
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND,
};
use windows_sys::Win32::Graphics::Gdi::*;

use crate::icon::{self, MenuIcon};
use crate::platform::shell::wide;

// Palette (0xRRGGBB), close to Windows 11 dark flyouts.
pub const BG: u32 = 0x202020;
pub const CARD: u32 = 0x2D2D2D;
pub const CARD_HOVER: u32 = 0x383838;
pub const LINE: u32 = 0x3A3A3A;
pub const TEXT: u32 = 0xFFFFFF;
pub const SUBTEXT: u32 = 0xA8A8A8;
pub const ACCENT: u32 = 0xF5B342;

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
    let on: i32 = 1;
    DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, &on as *const _ as _, 4);
    let round = DWMWCP_ROUND;
    DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &round as *const _ as _, 4);
    let border: u32 = colorref(LINE);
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

pub struct Canvas<'a> {
    pub px: &'a mut [u32],
    pub w: i32,
    pub h: i32,
}

impl Canvas<'_> {
    pub fn blend(&mut self, x: i32, y: i32, rgb: u32, a: f64) {
        if a <= 0.0 || x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let i = (y * self.w + x) as usize;
        let d = self.px[i];
        let mix = |sh: u32| {
            let s = ((rgb >> sh) & 0xFF) as f64;
            let t = ((d >> sh) & 0xFF) as f64;
            ((s * a + t * (1.0 - a)).round() as u32) << sh
        };
        self.px[i] = mix(16) | mix(8) | mix(0);
    }

    pub fn fill(&mut self, rgb: u32) {
        self.px.iter_mut().for_each(|p| *p = rgb);
    }

    fn rrect_cov(r: R, rad: f64, x: i32, y: i32) -> f64 {
        let (cx, cy, hw, hh) = (r.x + r.w / 2.0, r.y + r.h / 2.0, r.w / 2.0, r.h / 2.0);
        let rad = rad.min(hw).min(hh);
        let (px, py) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
        let qx = (px.abs() - (hw - rad)).max(0.0);
        let qy = (py.abs() - (hh - rad)).max(0.0);
        let dist = (qx * qx + qy * qy).sqrt() - rad;
        (0.5 - dist).clamp(0.0, 1.0)
    }

    /// Anti-aliased rounded rectangle.
    pub fn rrect(&mut self, r: R, rad: f64, rgb: u32) {
        for y in r.y.floor() as i32 - 1..(r.y + r.h).ceil() as i32 + 1 {
            for x in r.x.floor() as i32 - 1..(r.x + r.w).ceil() as i32 + 1 {
                self.blend(x, y, rgb, Self::rrect_cov(r, rad, x, y));
            }
        }
    }

    /// Rounded rectangle filled with a vertical gradient.
    pub fn rrect_grad(&mut self, r: R, rad: f64, top: u32, bottom: u32) {
        for y in r.y.floor() as i32..(r.y + r.h).ceil() as i32 {
            let f = ((y as f64 - r.y) / r.h).clamp(0.0, 1.0);
            let mix = |sh: u32| {
                let (a, b) = (((top >> sh) & 0xFF) as f64, ((bottom >> sh) & 0xFF) as f64);
                ((a + (b - a) * f).round() as u32) << sh
            };
            let rgb = mix(16) | mix(8) | mix(0);
            for x in r.x.floor() as i32..(r.x + r.w).ceil() as i32 {
                self.blend(x, y, rgb, Self::rrect_cov(r, rad, x, y));
            }
        }
    }

    pub fn dot(&mut self, cx: f64, cy: f64, r: f64, rgb: u32, alpha: f64) {
        for y in (cy - r - 1.0).floor() as i32..=(cy + r + 1.0).ceil() as i32 {
            for x in (cx - r - 1.0).floor() as i32..=(cx + r + 1.0).ceil() as i32 {
                let d = ((x as f64 + 0.5 - cx).powi(2) + (y as f64 + 0.5 - cy).powi(2)).sqrt();
                self.blend(x, y, rgb, (r - d + 0.5).clamp(0.0, 1.0) * alpha);
            }
        }
    }

    pub fn icon(&mut self, kind: MenuIcon, x: f64, y: f64, size: f64) {
        let n = size.round() as i32;
        for j in 0..n {
            for i in 0..n {
                let (a, rgb) = icon::shape(kind, i as f64, j as f64, size);
                self.blend(x as i32 + i, y as i32 + j, rgb, a);
            }
        }
    }

    /// A horizontal slider: track, filled part and knob. `v` is 0..=1.
    pub fn slider(&mut self, track: R, v: f64, s: f64, active: bool) {
        self.rrect(track, track.h / 2.0, LINE);
        self.rrect(R { w: (track.w * v).max(track.h), ..track }, track.h / 2.0, ACCENT);
        let (kx, ky) = (track.x + track.w * v, track.y + track.h / 2.0);
        let big = if active { 11.0 } else { 10.0 };
        self.dot(kx, ky, big * s, 0x454545, 1.0);
        self.dot(kx, ky, (big - 4.0) * s, ACCENT, 1.0);
    }

    /// An on/off switch.
    pub fn toggle(&mut self, t: R, on: bool, s: f64) {
        if on {
            self.rrect(t, t.h / 2.0, ACCENT);
            self.dot(t.x + t.w - t.h / 2.0, t.y + t.h / 2.0, 6.0 * s, BG, 1.0);
        } else {
            self.rrect(t, t.h / 2.0, 0x9A9A9A);
            self.rrect(t.inset(s), t.h / 2.0 - s, BG);
            self.dot(t.x + t.h / 2.0, t.y + t.h / 2.0, 5.0 * s, 0xCFCFCF, 1.0);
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
        Canvas { px: std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize), w: self.w, h: self.h }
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
