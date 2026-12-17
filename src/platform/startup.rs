//! "Open when Windows starts": the per-user Run registry value.

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows_registry::CURRENT_USER;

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

/// The command Windows runs for us at sign-in, if any (possibly an older copy).
pub fn command() -> Option<String> {
    // Missing key or value both mean "not set up", which is what None says.
    CURRENT_USER.open(RUN_KEY).and_then(|k| k.get_string(RUN_VALUE)).ok()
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
    let key = CURRENT_USER.create(RUN_KEY).map_err(|e| format!("opening the Run key failed: {}", e.message()))?;
    match exe {
        Some(p) => key.set_string(RUN_VALUE, command_for(p)).map_err(|e| format!("saving the start-up entry failed: {}", e.message())),
        None => match key.remove_value(RUN_VALUE) {
            Err(e) if e.code() != ERROR_FILE_NOT_FOUND.to_hresult() => {
                Err(format!("removing the start-up entry failed: {}", e.message()))
            }
            _ => Ok(()), // removed, or already off
        },
    }
}
