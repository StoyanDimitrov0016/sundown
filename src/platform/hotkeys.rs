//! Global keyboard shortcuts: modifiers from settings + Up / Down / A, through
//! Tauri's `global-hotkey` crate. Presses are posted to the app's window.

use std::cell::RefCell;

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hotkey {
    Brighter,
    Dimmer,
    ToggleAuto,
}

/// Each shortcut's key, name, and whether holding it repeats.
const ALL: [(Hotkey, Code, &str, bool); 3] = [
    (Hotkey::Brighter, Code::ArrowUp, "Up", true),
    (Hotkey::Dimmer, Code::ArrowDown, "Down", true),
    (Hotkey::ToggleAuto, Code::KeyA, "A", false),
];

thread_local! {
    static MANAGER: RefCell<Option<GlobalHotKeyManager>> = const { RefCell::new(None) };
    /// What is registered now, to unregister and to map presses back.
    static ACTIVE: RefCell<Vec<(HotKey, Hotkey)>> = const { RefCell::new(Vec::new()) };
}

/// What got registered, for showing in the panel.
#[derive(Default, Clone)]
pub struct Registered {
    /// "Ctrl+Alt+Win", empty when shortcuts are off.
    pub label: String,
    /// Shortcuts another app already owns, e.g. "Ctrl+Alt+Win+Up".
    pub taken: Vec<String>,
}

/// "ctrl+alt+win" -> (modifiers, "Ctrl+Alt+Win"). Unknown words are ignored.
fn parse(spec: &str) -> (Modifiers, String) {
    let mut mods = Modifiers::empty();
    let mut names = Vec::new();
    for part in spec.split('+').map(|p| p.trim().to_lowercase()) {
        let (m, n) = match part.as_str() {
            "ctrl" | "control" => (Modifiers::CONTROL, "Ctrl"),
            "alt" => (Modifiers::ALT, "Alt"),
            "shift" => (Modifiers::SHIFT, "Shift"),
            "win" => (Modifiers::META, "Win"),
            _ => continue,
        };
        mods |= m;
        names.push(n);
    }
    (mods, names.join("+"))
}

/// Call once: `on_press(id)` runs for every press; pass the id to `which`.
pub fn listen(on_press: impl Fn(u32) + Send + Sync + 'static) {
    GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
        if e.state == HotKeyState::Pressed {
            on_press(e.id);
        }
    }));
}

/// The shortcut a press id belongs to.
pub fn which(id: u32) -> Option<Hotkey> {
    ACTIVE.with(|a| a.borrow().iter().find(|(k, _)| k.id() == id).map(|(_, h)| *h))
}

/// (Re)register the shortcuts.
pub fn register(spec: &str) -> Registered {
    let (mods, label) = parse(spec);
    let mut out = Registered { label, taken: Vec::new() };
    MANAGER.with(|m| {
        let mut m = m.borrow_mut();
        if m.is_none() {
            match GlobalHotKeyManager::new() {
                Ok(manager) => *m = Some(manager),
                Err(e) => crate::problems::log(&format!("shortcuts unavailable: {e}")),
            }
        }
        let Some(manager) = m.as_ref() else {
            out.taken = ALL.iter().map(|(_, _, name, _)| format!("{}+{name}", out.label)).collect();
            return;
        };
        ACTIVE.with(|a| {
            let mut active = a.borrow_mut();
            for (key, _) in active.drain(..) {
                let _ = manager.unregister(key);
            }
            if mods.is_empty() {
                return;
            }
            for (which, code, name, repeat) in ALL {
                let key = HotKey::new_with_repeat(Some(mods), code, repeat);
                match manager.register(key) {
                    Ok(()) => active.push((key, which)),
                    Err(_) => out.taken.push(format!("{}+{name}", out.label)),
                }
            }
        });
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_modifiers() {
        assert_eq!(parse("ctrl+alt+win"), (Modifiers::CONTROL | Modifiers::ALT | Modifiers::META, "Ctrl+Alt+Win".into()));
        assert_eq!(parse(" Shift + CTRL "), (Modifiers::SHIFT | Modifiers::CONTROL, "Shift+Ctrl".into()));
        assert_eq!(parse(""), (Modifiers::empty(), String::new()));
    }
}
