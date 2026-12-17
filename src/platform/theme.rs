//! The Windows app theme (light or dark), read from the registry, and popup
//! menus that follow it. Win32 has no public API for dark menus; these are the
//! uxtheme.dll exports Explorer and Notepad use (ordinals 133/135/136, stable
//! since Windows 10 1903). If they are missing, menus simply stay light.

use std::sync::atomic::{AtomicBool, Ordering};

use windows_registry::CURRENT_USER;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

use crate::platform::shell::wide;

fn uxtheme(ordinal: usize) -> Option<unsafe extern "system" fn() -> isize> {
    unsafe {
        let ux = LoadLibraryW(wide("uxtheme.dll").as_ptr());
        if ux.is_null() {
            return None;
        }
        GetProcAddress(ux, ordinal as *const u8)
    }
}

/// Call once for the window that owns the menus.
pub fn dark_menus(hwnd: HWND) {
    unsafe {
        if let Some(f) = uxtheme(135) {
            // SetPreferredAppMode(AllowDark = 1): dark when the system app theme is dark
            let f: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            f(1);
        }
        if let Some(f) = uxtheme(133) {
            // AllowDarkModeForWindow(hwnd, true)
            let f: unsafe extern "system" fn(HWND, i32) -> i32 = std::mem::transmute(f);
            f(hwnd, 1);
        }
    }
    refresh();
}

static LIGHT: AtomicBool = AtomicBool::new(false);

/// True when Windows uses the light theme for apps.
pub fn light() -> bool {
    LIGHT.load(Ordering::Relaxed)
}

/// Windows' "Choose your app mode" setting; dark if it can't be read.
/// `SUNDOWN_THEME=light` or `dark` overrides it, for docs/screenshots.ps1.
fn read_light() -> bool {
    match std::env::var("SUNDOWN_THEME").as_deref() {
        Ok("light") => return true,
        Ok("dark") => return false,
        _ => {}
    }
    CURRENT_USER
        .open(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .and_then(|k| k.get_u32("AppsUseLightTheme"))
        .is_ok_and(|v| v == 1)
}

/// Re-read the theme (at start, and after the user switches light/dark).
pub fn refresh() {
    LIGHT.store(read_light(), Ordering::Relaxed);
    if let Some(f) = uxtheme(136) {
        // FlushMenuThemes()
        unsafe { f() };
    }
}
