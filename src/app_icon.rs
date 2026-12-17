//! The app icon: assets/sundown.svg rendered into `assets/sundown.ico`, which
//! build.rs embeds in the exe, so this code only runs in tests. After changing
//! the SVG, run `cargo test -- --ignored write_app_icon` to regenerate it.

use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Tree};

/// Sizes in the .ico: small icons at 100-250% scaling, and larger ones for
/// search, the Start menu and Explorer's big views.
pub const SIZES: [u32; 10] = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256];

/// Straight-alpha RGBA pixels of the icon at `size` px.
pub fn rgba(size: u32) -> Vec<u8> {
    let svg = include_str!("../assets/sundown.svg");
    let tree = Tree::from_str(svg, &Options::default(), &Default::default()).expect("assets/sundown.svg is valid");
    let mut px = Pixmap::new(size, size).expect("icon-sized pixmap");
    let k = size as f32 / tree.size().width();
    resvg::render(&tree, Transform::from_scale(k, k), &mut px.as_mut());
    px.pixels().iter().flat_map(|p| {
        let c = p.demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    }).collect()
}

/// A .ico file with one image per size in `SIZES` (the `ico` crate stores
/// them as PNG, since the tile's edges are anti-aliased).
pub fn ico() -> Vec<u8> {
    let mut dir = ico::IconDir::new(ico::ResourceType::Icon);
    for &size in &SIZES {
        let image = ico::IconImage::from_rgba_data(size, size, rgba(size));
        dir.add_entry(ico::IconDirEntry::encode(&image).expect("encoding an in-memory image"));
    }
    let mut out = Vec::new();
    dir.write(&mut out).expect("writing to memory");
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
        let px = rgba(32);
        assert_eq!(px[3], 0, "corner is transparent");
        assert_eq!(px[(16 * 32 + 16) * 4 + 3], 255, "centre is opaque");
    }
}
