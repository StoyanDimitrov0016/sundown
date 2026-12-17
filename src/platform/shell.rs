//! Small Win32 helpers shared by the window modules.

/// UTF-16, NUL-terminated, for Win32 string parameters.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Open a URL or settings page (e.g. "ms-settings:privacy-location").
pub fn open(target: &str) {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    unsafe {
        ShellExecuteW(
            std::ptr::null_mut(), wide("open").as_ptr(), wide(target).as_ptr(),
            std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL,
        );
    }
}

/// "Windows 11 Pro 24H2 (build 26100)", for diagnostic reports.
pub fn windows_version() -> String {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let read = |name: &str| -> Option<String> {
        let mut buf = [0u16; 128];
        let mut len = (buf.len() * 2) as u32;
        let key = wide(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
        let ok = unsafe {
            RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut len)
        } == 0;
        ok.then(|| String::from_utf16_lossy(&buf[..len as usize / 2]).trim_end_matches('\0').to_string())
    };
    // ProductName still says "Windows 10" on Windows 11; the build number tells them apart.
    let build: u32 = read("CurrentBuildNumber").and_then(|b| b.parse().ok()).unwrap_or(0);
    let product = read("ProductName").unwrap_or_else(|| "Windows".into());
    let product = if build >= 22000 { product.replace("Windows 10", "Windows 11") } else { product };
    format!("{product} {} (build {build})", read("DisplayVersion").unwrap_or_default())
}

/// The Start menu shortcut that makes the app findable in Windows search.
pub fn start_menu_entry() -> Option<std::path::PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(std::path::PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs\Sundown.lnk"))
}

/// Create (or update) the Start menu shortcut to `exe`.
pub fn add_to_start_menu(exe: &std::path::Path) -> Result<(), String> {
    use windows::core::{Interface, HSTRING};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

    let lnk = start_menu_entry().ok_or("APPDATA is not set")?;
    let dir = exe.parent().ok_or("exe has no folder")?;
    unsafe {
        // S_FALSE (already initialised on this thread) is fine; real failures surface below.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(|e| e.message())?;
        link.SetPath(&HSTRING::from(exe.as_os_str())).map_err(|e| e.message())?;
        link.SetWorkingDirectory(&HSTRING::from(dir.as_os_str())).map_err(|e| e.message())?;
        link.SetDescription(&HSTRING::from("Dims your monitor after sunset")).map_err(|e| e.message())?;
        let file: IPersistFile = link.cast().map_err(|e| e.message())?;
        file.Save(&HSTRING::from(lnk.as_os_str()), true).map_err(|e| e.message())?;
    }
    Ok(())
}

/// Start `exe` on its own, so it outlives the terminal or process that started
/// it (a console's job object would otherwise close it along with the console).
pub fn launch_detached(exe: &std::path::Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    let dir = exe.parent().unwrap_or(std::path::Path::new("."));
    let start = |flags| std::process::Command::new(exe).current_dir(dir).creation_flags(flags).spawn().map(drop);
    // Breaking away is refused when the job doesn't allow it; then start normally.
    start(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB)
        .or_else(|_| start(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP))
}
