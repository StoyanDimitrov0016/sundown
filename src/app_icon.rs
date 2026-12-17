//! The app icon's artwork, "sunset tile": a rounded tile with a dusk
//! gradient, the sun setting on the horizon and a crescent moon. Designed on a
//! 20-unit grid and rendered with 6x6 supersampling.
//!
//! It is rendered once into `assets/sundown.ico`, which build.rs embeds in the
//! exe, so this code only runs in tests. After changing the artwork, run
//! `cargo test -- --ignored write_app_icon` to regenerate the file.

/// Sizes in the .ico: small icons at 100-250% scaling, and larger ones for
/// search and the Start menu (Windows scales the 64 px one up for bigger views).
pub const SIZES: [u32; 7] = [16, 20, 24, 32, 40, 48, 64];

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

/// Straight-alpha ARGB pixels, row by row from the top.
pub fn pixels(size: u32) -> Vec<u32> {
    let size = size as i32;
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
    px
}

/// A .ico file: one 32-bit image per size in `SIZES`.
pub fn ico() -> Vec<u8> {
    let images: Vec<Vec<u8>> = SIZES.iter().map(|&s| dib(s)).collect();
    let mut out = Vec::new();
    out.extend([0u16, 1, SIZES.len() as u16].iter().flat_map(|v| v.to_le_bytes()));
    let mut offset = 6 + 16 * SIZES.len() as u32;
    for (&s, img) in SIZES.iter().zip(&images) {
        let dim = if s >= 256 { 0 } else { s as u8 };
        out.extend([dim, dim, 0, 0]);
        out.extend(1u16.to_le_bytes()); // planes
        out.extend(32u16.to_le_bytes()); // bits per pixel
        out.extend((img.len() as u32).to_le_bytes());
        out.extend(offset.to_le_bytes());
        offset += img.len() as u32;
    }
    images.iter().for_each(|i| out.extend(i));
    out
}

/// One icon image: a BITMAPINFOHEADER (height doubled for the mask), the
/// pixels bottom-up as BGRA, then an all-zero 1-bit mask (alpha does the work).
fn dib(size: u32) -> Vec<u8> {
    let px = pixels(size);
    let mut out = Vec::new();
    for v in [40u32, size, size * 2] {
        out.extend(v.to_le_bytes());
    }
    out.extend(1u16.to_le_bytes());
    out.extend(32u16.to_le_bytes());
    out.extend([0u8; 24]); // compression, image size, resolution, colours: all 0
    for row in (0..size).rev() {
        for x in 0..size {
            out.extend(px[(row * size + x) as usize].to_le_bytes()); // ARGB as u32 = BGRA bytes
        }
    }
    let mask_row = size.div_ceil(32) * 4;
    out.extend(vec![0u8; (mask_row * size) as usize]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ICO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/sundown.ico");

    #[test]
    fn committed_icon_matches_the_artwork() {
        let committed = std::fs::read(ICO).expect("assets/sundown.ico exists");
        assert!(committed == ico(), "assets/sundown.ico is stale: run `cargo test -- --ignored write_app_icon`");
    }

    #[test]
    #[ignore = "writes assets/sundown.ico"]
    fn write_app_icon() {
        std::fs::write(ICO, ico()).expect("write assets/sundown.ico");
    }

    #[test]
    fn tile_is_opaque_inside_and_clear_at_the_corners() {
        let px = pixels(32);
        assert_eq!(px[0] >> 24, 0, "corner is transparent");
        assert_eq!(px[16 * 32 + 16] >> 24, 255, "centre is opaque");
    }
}
