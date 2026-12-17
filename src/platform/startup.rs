//! "Open when Windows starts": the per-user Run registry value.

use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_READ, KEY_WRITE, REG_SZ,
};

use windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND;

use crate::platform::shell::wide;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "Sundown";

/// Added to the start-up command, so a sign-in start stays in the tray
/// instead of opening the panel.
pub const FLAG: &str = "--startup";

fn command_for(exe: &Path) -> String {
    format!("\"{}\" {FLAG}", exe.display())
}

fn this_exe() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| format!("can't find this program's path: {e}"))
}

/// Registry calls return a Win32 error code; 0 is success.
fn check(code: u32, what: &str) -> Result<(), String> {
    match code {
        0 => Ok(()),
        c => Err(format!("{what} failed (Windows error {c})")),
    }
}

fn open_key(access: u32) -> Result<HKEY, String> {
    let mut key: HKEY = null_mut();
    check(unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), 0, access, &mut key) }, "opening the Run key")?;
    Ok(key)
}

/// The command Windows runs for us at sign-in, if any (possibly an older copy).
pub fn command() -> Option<String> {
    // Missing key or value both mean "not set up", which is what None says.
    let key = open_key(KEY_READ).ok()?;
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
    match (command(), this_exe()) {
        (Some(c), Ok(exe)) => c.eq_ignore_ascii_case(&command_for(&exe)),
        _ => false,
    }
}

pub fn set(on: bool) -> Result<(), String> {
    let exe = if on { Some(this_exe()?) } else { None };
    set_for(exe.as_deref())
}

/// Start `exe` at sign-in, or nothing (None).
pub fn set_for(exe: Option<&Path>) -> Result<(), String> {
    let key = open_key(KEY_WRITE)?;
    let result = unsafe {
        match exe {
            Some(p) => {
                let v = wide(&command_for(p));
                let bytes = (v.len() * 2) as u32;
                check(RegSetValueExW(key, wide(RUN_VALUE).as_ptr(), 0, REG_SZ, v.as_ptr() as *const u8, bytes), "saving the start-up entry")
            }
            None => match RegDeleteValueW(key, wide(RUN_VALUE).as_ptr()) {
                ERROR_FILE_NOT_FOUND => Ok(()), // already off
                c => check(c, "removing the start-up entry"),
            },
        }
    };
    unsafe { RegCloseKey(key) };
    result
}
