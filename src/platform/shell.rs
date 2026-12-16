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
