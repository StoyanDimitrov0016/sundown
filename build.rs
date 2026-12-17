//! Embeds assets/sundown.ico in the exe, so Windows search, the Start menu,
//! Explorer and the tray all show the app's icon.
//!
//! The MSVC linker takes a compiled resource (.res) file directly, so this
//! writes one by hand: no resource compiler or extra crate needed. The format:
//! a sequence of records, each a 32-byte header (type id, name id, ...) and
//! its data padded to 4 bytes. An icon becomes one RT_ICON record per image
//! plus an RT_GROUP_ICON directory that lists them.

use std::path::Path;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
/// The group's id; the app loads its icon by this number.
const ICON_ID: u16 = 1;
const LANG_EN_US: u16 = 0x0409;

fn main() {
    println!("cargo:rerun-if-changed=assets/sundown.ico");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        println!("cargo:warning=the app icon is only embedded with the MSVC toolchain");
        return;
    }
    let ico = std::fs::read("assets/sundown.ico").expect("assets/sundown.ico is part of the repository");
    let out = Path::new(&std::env::var("OUT_DIR").expect("cargo sets OUT_DIR")).join("sundown.res");
    std::fs::write(&out, res(&ico)).expect("write the resource file");
    println!("cargo:rustc-link-arg-bins={}", out.display());
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

/// One resource record with numeric type and name.
fn record(out: &mut Vec<u8>, kind: u16, id: u16, flags: u16, data: &[u8]) {
    out.extend((data.len() as u32).to_le_bytes()); // data size
    out.extend(32u32.to_le_bytes()); // header size
    for v in [0xFFFF, kind, 0xFFFF, id] {
        out.extend(v.to_le_bytes()); // ordinal type, ordinal name
    }
    out.extend(0u32.to_le_bytes()); // data version
    out.extend(flags.to_le_bytes());
    out.extend(LANG_EN_US.to_le_bytes());
    out.extend([0u8; 8]); // version, characteristics
    out.extend(data);
    out.resize(out.len().next_multiple_of(4), 0);
}

fn res(ico: &[u8]) -> Vec<u8> {
    assert_eq!((u16_at(ico, 0), u16_at(ico, 2)), (0, 1), "assets/sundown.ico is not an icon file");
    let count = u16_at(ico, 4) as usize;
    let mut out = Vec::new();
    record(&mut out, 0, 0, 0, &[]); // every .res file starts with an empty record
    let mut group = Vec::new();
    group.extend([0u16, 1, count as u16].iter().flat_map(|v| v.to_le_bytes()));
    for n in 0..count {
        let e = 6 + 16 * n; // the .ico's directory entry
        let (size, offset) = (u32_at(ico, e + 8) as usize, u32_at(ico, e + 12) as usize);
        let image_id = n as u16 + 1;
        record(&mut out, RT_ICON, image_id, 0x1010, &ico[offset..offset + size]); // moveable, discardable
        group.extend(&ico[e..e + 12]); // width, height, colours, reserved, planes, bits, bytes
        group.extend(image_id.to_le_bytes());
    }
    record(&mut out, RT_GROUP_ICON, ICON_ID, 0x1030, &group); // + pure
    out
}
