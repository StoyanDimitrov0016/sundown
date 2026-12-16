//! Dark popup menus that follow the Windows app theme. Win32 has no public API
//! for this; these are the uxtheme.dll exports Explorer and Notepad use
//! (ordinals 133/135/136, stable since Windows 10 1903). If they are missing
//! menus simply stay light.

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

/// Re-read the theme (after the user switches light/dark).
pub fn refresh() {
    if let Some(f) = uxtheme(136) {
        // FlushMenuThemes()
        unsafe { f() };
    }
}
