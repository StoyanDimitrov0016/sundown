//! The app icon (from the exe's resources) and the menu/panel icons, drawn in code.

use std::ptr::{null, null_mut};

use windows_sys::Win32::Graphics::Gdi::{
    CreateDIBSection, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows_sys::core::PCWSTR;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, LoadImageW, HICON, IMAGE_ICON, LR_DEFAULTCOLOR, SM_CXSMICON};

fn disk(x: f64, y: f64, cx: f64, cy: f64, r: f64) -> f64 {
    let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
    (r - d + 0.5).clamp(0.0, 1.0)
}

/// The app's icon, "sunset tile", from the exe's resources (see `app_icon`
/// for where it is drawn), at the size Windows uses for tray icons.
pub fn app_icon() -> HICON {
    unsafe {
        let size = GetSystemMetrics(SM_CXSMICON).max(16);
        // 1 = the icon's resource id, written by build.rs.
        LoadImageW(GetModuleHandleW(null()), 1 as PCWSTR, IMAGE_ICON, size, size, LR_DEFAULTCOLOR) as HICON
    }
}

// ---------------------------------------------------------------------------
// Menu icons: small premultiplied-alpha bitmaps drawn from simple shapes.

use windows_sys::Win32::Graphics::Gdi::HBITMAP;

#[derive(Clone, Copy)]
pub enum MenuIcon {
    Day,
    Night,
    Auto,
    Settings,
    Exit,
    Close,
    ChevronLeft,
    ChevronRight,
    ArrowUp,
    ArrowDown,
}

fn seg(x: f64, y: f64, a: (f64, f64), b: (f64, f64), w: f64) -> f64 {
    let (px, py, bx, by) = (x - a.0, y - a.1, b.0 - a.0, b.1 - a.1);
    let h = ((px * bx + py * by) / (bx * bx + by * by)).clamp(0.0, 1.0);
    let d = ((px - bx * h).powi(2) + (py - by * h).powi(2)).sqrt();
    (w / 2.0 - d + 0.5).clamp(0.0, 1.0)
}

fn rays(x: f64, y: f64, c: f64, r0: f64, r1: f64, w: f64) -> f64 {
    let mut a: f64 = 0.0;
    for i in 0..8 {
        let t = i as f64 * std::f64::consts::PI / 4.0;
        let (dx, dy) = (t.cos(), t.sin());
        a = a.max(seg(x, y, (c + dx * r0, c + dy * r0), (c + dx * r1, c + dy * r1), w));
    }
    a
}

pub fn shape(kind: MenuIcon, x: f64, y: f64, s: f64) -> (f64, u32) {
    let c = (s - 1.0) / 2.0;
    match kind {
        MenuIcon::Day => (disk(x, y, c, c, s * 0.2).max(rays(x, y, c, s * 0.31, s * 0.44, s * 0.09)), 0xFFD54F),
        MenuIcon::Night => (
            disk(x, y, c, c, s * 0.38) * (1.0 - disk(x, y, c + s * 0.24, c - s * 0.16, s * 0.32)),
            0xB8C8FF,
        ),
        // Outline icons: Lucide's own paths (24-unit grid, 2-unit round strokes).
        MenuIcon::Auto => (outline(Outline::Clock, x, y, s), 0x8AB4F8),
        MenuIcon::Settings => (outline(Outline::Settings, x, y, s), 0xC4C7C5),
        MenuIcon::Exit => (outline(Outline::Power, x, y, s), 0xF28B82),
        MenuIcon::Close => (outline(Outline::X, x, y, s), 0xC4C7C5),
        MenuIcon::ChevronLeft => (outline(Outline::ChevronLeft, x, y, s), 0xFFFFFF),
        MenuIcon::ChevronRight => (outline(Outline::ChevronRight, x, y, s), 0xA8A8A8),
        MenuIcon::ArrowUp => (outline(Outline::ArrowUp, x, y, s), 0xE6E6E6),
        MenuIcon::ArrowDown => (outline(Outline::ArrowDown, x, y, s), 0xE6E6E6),
    }
}

/// A 32-bit premultiplied ARGB bitmap for `MENUITEMINFOW::hbmpItem`.
pub fn menu_bitmap(kind: MenuIcon) -> HBITMAP {
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
    let s = size as f64;
    unsafe {
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut bits: *mut core::ffi::c_void = null_mut();
        let bmp = CreateDIBSection(null_mut(), &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bmp.is_null() || bits.is_null() {
            return null_mut();
        }
        let px = std::slice::from_raw_parts_mut(bits as *mut u32, (size * size) as usize);
        for y in 0..size {
            for x in 0..size {
                let (a, rgb) = shape(kind, x as f64, y as f64, s);
                let a = a.clamp(0.0, 1.0);
                let ch = |shift: u32| ((((rgb >> shift) & 0xFF) as f64) * a).round() as u32;
                px[(y * size + x) as usize] =
                    (((a * 255.0).round() as u32) << 24) | (ch(16) << 16) | (ch(8) << 8) | ch(0);
            }
        }
        bmp
    }
}

// ---------------------------------------------------------------------------
// Lucide icons (https://lucide.dev, ISC licence), drawn from their SVG paths.
// They are built into the program, so they are parsed once and trusted: the
// test below proves every one parses, which makes the `expect` unreachable.

use std::sync::OnceLock;

use crate::svg::{self, Lines};

#[derive(Clone, Copy)]
enum Outline {
    Settings,
    Power,
    Clock,
    ChevronLeft,
    ChevronRight,
    ArrowUp,
    ArrowDown,
    X,
}

/// SVG path data, in `Outline` order.
const OUTLINES: [&str; 8] = [
    // settings
    "M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915 M15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0",
    "M12 2v10 M18.4 6.6a9 9 0 1 1-12.77.04",                // power
    "M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0 M12 6v6l4 2", // clock
    "M15 18 9 12 15 6",                                     // chevron-left
    "M9 18 15 12 9 6",                                      // chevron-right
    "M5 12l7-7 7 7 M12 19V5",                               // arrow-up
    "M12 5v14 M19 12l-7 7-7-7",                             // arrow-down
    "M18 6 6 18 M6 6l12 12",                                // x
];

fn parsed() -> &'static [Lines] {
    static PARSED: OnceLock<Vec<Lines>> = OnceLock::new();
    PARSED.get_or_init(|| {
        OUTLINES.iter().map(|d| svg::flatten(d).expect("built-in icon paths are valid (tested)")).collect()
    })
}

/// Coverage at pixel (x, y) of an s-px icon: Lucide's 2-unit stroke on a 24-unit grid.
fn outline(icon: Outline, x: f64, y: f64, s: f64) -> f64 {
    svg::stroke(&parsed()[icon as usize], 24.0, 2.0, x, y, s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_built_in_outline_parses() {
        for d in OUTLINES {
            let lines = svg::flatten(d).unwrap_or_else(|e| panic!("{d}: {e}"));
            assert!(lines.iter().all(|l| l.len() >= 2), "{d}: empty stroke");
        }
    }
}
