//! Global keyboard shortcuts: modifiers from settings + Up / Down / A.

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, VK_DOWN, VK_UP,
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hotkey {
    Brighter,
    Dimmer,
    ToggleAuto,
}

const ALL: [(Hotkey, u32, &str); 3] = [
    (Hotkey::Brighter, VK_UP as u32, "Up"),
    (Hotkey::Dimmer, VK_DOWN as u32, "Down"),
    (Hotkey::ToggleAuto, 'A' as u32, "A"),
];

impl Hotkey {
    /// The hotkey for a WM_HOTKEY id.
    pub fn from_id(id: usize) -> Option<Hotkey> {
        ALL.get(id.checked_sub(1)?).map(|k| k.0)
    }
}

/// What got registered, for showing in the panel.
#[derive(Default, Clone)]
pub struct Registered {
    /// "Ctrl+Alt+Win", empty when shortcuts are off.
    pub label: String,
    /// Shortcuts another app already owns, e.g. "Ctrl+Alt+Win+Up".
    pub taken: Vec<String>,
}

/// "ctrl+alt+win" -> (MOD_ flags, "Ctrl+Alt+Win"). Unknown words are ignored.
fn parse(spec: &str) -> (u32, String) {
    let mut mods = 0;
    let mut names = Vec::new();
    for part in spec.split('+').map(|p| p.trim().to_lowercase()) {
        let (m, n) = match part.as_str() {
            "ctrl" | "control" => (MOD_CONTROL, "Ctrl"),
            "alt" => (MOD_ALT, "Alt"),
            "shift" => (MOD_SHIFT, "Shift"),
            "win" => (MOD_WIN, "Win"),
            _ => continue,
        };
        mods |= m;
        names.push(n);
    }
    (mods, names.join("+"))
}

/// (Re)register the shortcuts on `hwnd`.
pub fn register(hwnd: HWND, spec: &str) -> Registered {
    let (mods, label) = parse(spec);
    let mut out = Registered { label, taken: Vec::new() };
    for i in 0..ALL.len() {
        unsafe { UnregisterHotKey(hwnd, i as i32 + 1) };
    }
    if mods == 0 {
        return out;
    }
    for (i, (key, vk, name)) in ALL.iter().enumerate() {
        let m = if *key == Hotkey::ToggleAuto { mods | MOD_NOREPEAT } else { mods };
        if unsafe { RegisterHotKey(hwnd, i as i32 + 1, m, *vk) } == 0 {
            out.taken.push(format!("{}+{}", out.label, name));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_modifiers() {
        assert_eq!(parse("ctrl+alt+win"), (MOD_CONTROL | MOD_ALT | MOD_WIN, "Ctrl+Alt+Win".into()));
        assert_eq!(parse(" Shift + CTRL "), (MOD_SHIFT | MOD_CONTROL, "Shift+Ctrl".into()));
        assert_eq!(parse(""), (0, String::new()));
    }

    #[test]
    fn ids_map_back() {
        assert_eq!(Hotkey::from_id(1), Some(Hotkey::Brighter));
        assert_eq!(Hotkey::from_id(3), Some(Hotkey::ToggleAuto));
        assert_eq!(Hotkey::from_id(0), None);
        assert_eq!(Hotkey::from_id(9), None);
    }
}
