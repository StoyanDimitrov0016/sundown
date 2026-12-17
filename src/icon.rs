//! The menu and panel icons: SVG files in assets/icons (Lucide's outline icons,
//! https://lucide.dev, ISC licence, plus a sun and a moon), built into the
//! program and drawn with resvg. They are trusted: a test proves every one
//! parses, which makes the `expect` unreachable.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use resvg::tiny_skia::{Pixmap, PixmapMut, Transform};
use resvg::usvg::{Options, Tree};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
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

impl MenuIcon {
    #[cfg(test)]
    const ALL: [MenuIcon; 10] = [
        MenuIcon::Day,
        MenuIcon::Night,
        MenuIcon::Auto,
        MenuIcon::Settings,
        MenuIcon::Exit,
        MenuIcon::Close,
        MenuIcon::ChevronLeft,
        MenuIcon::ChevronRight,
        MenuIcon::ArrowUp,
        MenuIcon::ArrowDown,
    ];

    /// The SVG, drawn in `currentColor` on a 24-unit grid.
    fn svg(self) -> &'static str {
        match self {
            MenuIcon::Day => include_str!("../assets/icons/sun.svg"),
            MenuIcon::Night => include_str!("../assets/icons/moon.svg"),
            MenuIcon::Auto => include_str!("../assets/icons/clock.svg"),
            MenuIcon::Settings => include_str!("../assets/icons/settings.svg"),
            MenuIcon::Exit => include_str!("../assets/icons/power.svg"),
            MenuIcon::Close => include_str!("../assets/icons/x.svg"),
            MenuIcon::ChevronLeft => include_str!("../assets/icons/chevron-left.svg"),
            MenuIcon::ChevronRight => include_str!("../assets/icons/chevron-right.svg"),
            MenuIcon::ArrowUp => include_str!("../assets/icons/arrow-up.svg"),
            MenuIcon::ArrowDown => include_str!("../assets/icons/arrow-down.svg"),
        }
    }

    /// The colour it is drawn in (0xRRGGBB), for the current theme.
    fn color(self) -> u32 {
        if !crate::draw::pal().dark {
            return match self {
                MenuIcon::Day => 0xE6A100,
                MenuIcon::Night => 0x5A6BC0,
                MenuIcon::Auto => 0x1A73E8,
                MenuIcon::Settings | MenuIcon::Close => 0x5F6368,
                MenuIcon::Exit => 0xD93025,
                MenuIcon::ChevronLeft => 0x1B1B1B,
                MenuIcon::ChevronRight => 0x707070,
                MenuIcon::ArrowUp | MenuIcon::ArrowDown => 0x404040,
            };
        }
        match self {
            MenuIcon::Day => 0xFFD54F,
            MenuIcon::Night => 0xB8C8FF,
            MenuIcon::Auto => 0x8AB4F8,
            MenuIcon::Settings | MenuIcon::Close => 0xC4C7C5,
            MenuIcon::Exit => 0xF28B82,
            MenuIcon::ChevronLeft => 0xFFFFFF,
            MenuIcon::ChevronRight => 0xA8A8A8,
            MenuIcon::ArrowUp | MenuIcon::ArrowDown => 0xE6E6E6,
        }
    }
}

fn parse(kind: MenuIcon, rgb: u32) -> Result<Tree, String> {
    let svg = kind.svg().replace("currentColor", &format!("#{rgb:06X}"));
    Tree::from_str(&svg, &Options::default(), &Default::default()).map_err(|e| format!("{kind:?}: {e}"))
}

/// The parsed icon, cached.
fn tree(kind: MenuIcon) -> Rc<Tree> {
    thread_local! {
        static CACHE: RefCell<HashMap<(MenuIcon, u32), Rc<Tree>>> = RefCell::new(HashMap::new());
    }
    let rgb = kind.color();
    CACHE.with(|c| {
        c.borrow_mut()
            .entry((kind, rgb))
            .or_insert_with(|| Rc::new(parse(kind, rgb).expect("built-in icons are valid (tested)")))
            .clone()
    })
}

/// Draw a `size`-px icon with its top-left corner at (x, y).
pub fn draw(target: &mut PixmapMut, kind: MenuIcon, x: f32, y: f32, size: f32) {
    let t = tree(kind);
    let k = size / t.size().width();
    resvg::render(&t, Transform::from_scale(k, k).post_translate(x, y), target);
}

/// Straight-alpha RGBA pixels of a `size`-px icon, for the tray menu.
pub fn rgba(kind: MenuIcon, size: u32) -> Vec<u8> {
    let Some(mut px) = Pixmap::new(size, size) else { return Vec::new() };
    draw(&mut px.as_mut(), kind, 0.0, 0.0, size as f32);
    px.pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_built_in_icon_parses_and_draws() {
        for kind in MenuIcon::ALL {
            parse(kind, kind.color()).unwrap_or_else(|e| panic!("{e}"));
            assert!(rgba(kind, 24).chunks(4).any(|p| p[3] > 200), "{kind:?} draws nothing");
        }
    }
}
