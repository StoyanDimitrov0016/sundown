//! "Open when Windows starts": the per-user Run registry value.

use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_READ, KEY_WRITE, REG_SZ,
};

use crate::win::wide;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "Sundown";

fn command_for(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}

fn this_exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}

fn open_key(access: u32) -> Option<HKEY> {
    let mut key: HKEY = null_mut();
    let ok = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), 0, access, &mut key) } == 0;
    ok.then_some(key)
}

/// The command Windows runs for us at sign-in, if any (possibly an older copy).
pub fn command() -> Option<String> {
    let key = open_key(KEY_READ)?;
    let mut buf = [0u16; 1024];
    let mut len = (buf.len() * 2) as u32;
    let ok = unsafe {
        RegQueryValueExW(key, wide(RUN_VALUE).as_ptr(), null(), null_mut(), buf.as_mut_ptr() as *mut u8, &mut len)
    } == 0;
    unsafe { RegCloseKey(key) };
    ok.then(|| String::from_utf16_lossy(&buf[..(len as usize / 2)]).trim_end_matches('\0').to_string())
}

/// True when Windows starts this very executable at sign-in.
pub fn enabled() -> bool {
    command().is_some_and(|c| c.eq_ignore_ascii_case(&command_for(&this_exe())))
}

pub fn set(on: bool) {
    set_for(on.then(this_exe).as_deref());
}

/// Start `exe` at sign-in, or nothing (None).
pub fn set_for(exe: Option<&Path>) {
    let Some(key) = open_key(KEY_WRITE) else { return };
    unsafe {
        match exe {
            Some(p) => {
                let v = wide(&command_for(p));
                RegSetValueExW(key, wide(RUN_VALUE).as_ptr(), 0, REG_SZ, v.as_ptr() as *const u8, (v.len() * 2) as u32);
            }
            None => {
                RegDeleteValueW(key, wide(RUN_VALUE).as_ptr());
            }
        }
        RegCloseKey(key);
    }
}
