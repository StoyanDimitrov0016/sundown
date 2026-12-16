//! Icons drawn in code (no resource files): the tray icon and the menu/panel icons.

use std::ptr::null_mut;

use windows_sys::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, GetSystemMetrics, HICON, ICONINFO, SM_CXSMICON,
};

fn disk(x: f64, y: f64, cx: f64, cy: f64, r: f64) -> f64 {
    let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
    (r - d + 0.5).clamp(0.0, 1.0)
}

fn in_disk(x: f64, y: f64, cx: f64, cy: f64, r: f64) -> bool {
    (x - cx).powi(2) + (y - cy).powi(2) <= r * r
}

fn in_rrect(x: f64, y: f64, x0: f64, y0: f64, x1: f64, y1: f64, r: f64) -> bool {
    let (cx, cy) = (x.clamp(x0 + r, x1 - r), y.clamp(y0 + r, y1 - r));
    x >= x0 && x <= x1 && y >= y0 && y <= y1 && (x - cx).powi(2) + (y - cy).powi(2) <= r * r
}

fn mix(a: u32, b: u32, t: f64) -> u32 {
    let ch = |sh: u32| {
        let (x, y) = (((a >> sh) & 0xFF) as f64, ((b >> sh) & 0xFF) as f64);
        ((x + (y - x) * t).round() as u32) << sh
    };
    ch(16) | ch(8) | ch(0)
}

/// The tray icon, "sunset tile": a rounded tile with a dusk gradient, the sun
/// setting on the horizon and a crescent moon. Designed on a 20-unit grid and
/// rendered with 6x6 supersampling at whatever size Windows asks for.
pub fn app_icon() -> HICON {
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
    let k = 20.0 / size as f64; // pixels -> design units
    const SS: usize = 6;
    type Layer = (fn(f64, f64) -> bool, fn(f64, f64) -> u32);
    // Layers, painted in order: (inside?, colour at that point)
    let layers: [Layer; 4] = [
        (|x, y| in_rrect(x, y, 0.8, 0.8, 19.2, 19.2, 4.8),
         |_, y| mix(0x2A3570, 0xF08A55, ((y / 20.0 - 0.05) / 0.70).clamp(0.0, 1.0))),
        (|x, y| in_rrect(x, y, 0.8, 0.8, 19.2, 19.2, 4.8) && y > 14.8, |_, _| 0x3B2433),
        (|x, y| in_disk(x, y, 10.0, 14.8, 4.8) && y <= 14.8, |_, _| 0xFFD866),
        (|x, y| in_disk(x, y, 14.0, 6.0, 3.0) && !in_disk(x, y, 15.4, 4.8, 2.5), |_, _| 0xF2F4FF),
    ];
    let mut px = vec![0u32; (size * size) as usize];
    for py in 0..size {
        for pxi in 0..size {
            // premultiplied accumulation
            let (mut r, mut g, mut b, mut a) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
            for (inside, colour) in layers.iter() {
                let mut hits = 0usize;
                let mut col = 0u32;
                for j in 0..SS {
                    for i in 0..SS {
                        let x = (pxi as f64 + (i as f64 + 0.5) / SS as f64) * k;
                        let y = (py as f64 + (j as f64 + 0.5) / SS as f64) * k;
                        if inside(x, y) {
                            if hits == 0 {
                                col = colour(x, y);
                            }
                            hits += 1;
                        }
                    }
                }
                let cov = hits as f64 / (SS * SS) as f64;
                if cov > 0.0 {
                    r = ((col >> 16) & 0xFF) as f64 * cov + r * (1.0 - cov);
                    g = ((col >> 8) & 0xFF) as f64 * cov + g * (1.0 - cov);
                    b = (col & 0xFF) as f64 * cov + b * (1.0 - cov);
                    a = cov + a * (1.0 - cov);
                }
            }
            if a > 0.0 {
                // icons take straight (non-premultiplied) alpha
                let un = |v: f64| ((v / a).round() as u32).min(255);
                px[(py * size + pxi) as usize] = (((a * 255.0).round() as u32) << 24) | (un(r) << 16) | (un(g) << 8) | un(b);
            }
        }
    }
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
        let color = CreateDIBSection(null_mut(), &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if color.is_null() || bits.is_null() {
            return null_mut();
        }
        std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u32, px.len());
        let row = ((size + 15) / 16 * 2) as usize;
        let mask_bits = vec![0u8; row * size as usize];
        let mask = CreateBitmap(size, size, 1, 1, mask_bits.as_ptr() as *const _);
        let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let icon = CreateIconIndirect(&info);
        DeleteObject(color);
        DeleteObject(mask);
        icon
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
