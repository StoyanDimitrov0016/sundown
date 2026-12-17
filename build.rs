//! Embeds assets/sundown.rc (the app icon and the version details) in the
//! exe, so Windows search, the Start menu, Explorer, Task Manager and the tray
//! all show Sundown's name and icon.

fn main() {
    let version = |part| std::env::var(part).expect("cargo sets the package version");
    let defines = [
        format!("VER_MAJOR={}", version("CARGO_PKG_VERSION_MAJOR")),
        format!("VER_MINOR={}", version("CARGO_PKG_VERSION_MINOR")),
        format!("VER_PATCH={}", version("CARGO_PKG_VERSION_PATCH")),
    ];
    println!("cargo:rerun-if-changed=assets/sundown.ico");
    embed_resource::compile("assets/sundown.rc", &defines)
        .manifest_required()
        .expect("embedding the app icon (needs the Windows SDK's resource compiler)");
}
