#![windows_subsystem = "windows"]
// Errors are handled or explicitly ignored with a reason, never unwrapped.
#![deny(clippy::unwrap_used)]
//! Sundown: a tiny tray app that sets the monitor's light over DDC/CI
//! and fades it after sunset.
//!
//! No arguments: start the tray app. With arguments: one-shot CLI
//!   sundown status          monitors, current light, today's schedule
//!   sundown light N         set the light to N % (same scale as the panel)
//!   sundown set [b=N] [c=N] set raw brightness and/or contrast
//!   sundown locate          ask Windows for this PC's location
//!   sundown install         copy to %LOCALAPPDATA%\Programs\Sundown and start it there

mod app;
#[cfg(test)]
mod app_icon;
mod config;
mod draw;
mod icon;
mod light;
mod osd;
mod panel;
mod platform;
mod problems;
mod report;
mod schedule;
mod sun;
mod sync;
mod svg;
mod tray;

use std::path::PathBuf;
use std::time::Duration;

use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_CLOSE};

use config::Settings;
use schedule::{Phase, Schedule};
use platform::location;
use platform::monitor::{Monitors, BRIGHTNESS, CONTRAST};
use platform::startup;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Opened by the user (Start menu, search, the exe): show the panel, so
    // they see it running. Started with Windows: stay quietly in the tray.
    match args.first().map(String::as_str) {
        None => return tray::run(true),
        Some(startup::FLAG) => return tray::run(false),
        _ => {}
    }
    // GUI-subsystem binary: borrow the parent's console for CLI output.
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    let code = cli(&args);
    std::process::exit(code);
}

macro_rules! println {
    // Unlike std's println!, don't panic when the output pipe closes early
    // (`sundown status | head`): there is nobody left to read the error.
    ($($t:tt)*) => {{ use std::io::Write; let _ = writeln!(std::io::stdout(), $($t)*); }};
}

fn set_all(b: Option<u32>, c: Option<u32>) -> usize {
    let mons = Monitors::open();
    let mut n = 0;
    for i in 0..mons.len() {
        if mons.get(i, BRIGHTNESS).is_none() {
            continue;
        }
        if let Some(v) = b { mons.set(i, BRIGHTNESS, v); }
        if let Some(v) = c { mons.set(i, CONTRAST, v); }
        n += 1;
    }
    n
}

fn cli(args: &[String]) -> i32 {
    let cfg = Settings::load();
    match args[0].as_str() {
        "status" => {
            let mons = Monitors::open();
            for i in 0..mons.len() {
                match (mons.get(i, BRIGHTNESS), mons.get(i, CONTRAST)) {
                    (Some((b, bm)), c) => {
                        let light = c.map(|(c, _)| cfg.scale().light_for(b, c) * 100.0).unwrap_or(0.0);
                        let c = c.map(|(c, cm)| format!("{c}/{cm}")).unwrap_or("n/a".into());
                        println!("monitor {i} ({}): light {light:.0}% (brightness {b}/{bm}, contrast {c})", mons.name(i));
                    }
                    _ => println!("monitor {i} ({}): no DDC/CI", mons.name(i)),
                }
            }
            println!("settings: {}", config::path().display());
            if let Some(e) = &cfg.unreadable {
                println!("problem: settings.json: {e}");
            }
            match (cfg.latitude, cfg.longitude) {
                (Some(a), Some(o)) => println!(
                    "location: {a:.4}, {o:.4} ({})",
                    if cfg.location_from_windows { "from Windows" } else { "set in settings.json" }
                ),
                _ => println!("location: unknown (run `sundown locate`)"),
            }
            match Schedule::at(&cfg, &crate::platform::clock::now()) {
                Some(s) => {
                    let h = sun::hhmm;
                    println!("sunrise {}  sunset {}", h(s.sunrise), h(s.sunset));
                    println!(
                        "up {} -> {} to {}%; down {} -> {} to {}%",
                        h(s.day_start), h(s.day_full), cfg.day_level, h(s.fade_start), h(s.fade_end), cfg.night_level
                    );
                    let phase = match s.phase {
                        Phase::Day => "day".to_string(),
                        Phase::Fading(t) => format!("fading ({:.0}% through)", t * 100.0),
                        Phase::Night => "night".to_string(),
                        Phase::Rising(t) => format!("brightening ({:.0}% through)", t * 100.0),
                    };
                    println!("now: {phase}, target light {:.0}%; next: {} at {}", s.level * 100.0, s.next.1, h(s.next.0));
                }
                None => println!("schedule off (no location yet)"),
            }
            println!("automatic: {}", cfg.auto);
            println!("start with Windows: {}", startup::enabled());
            0
        }
        "report" => {
            print!("{}", report::build(&cfg, &[]));
            0
        }
        "light" => {
            let Some(pct) = args.get(1).and_then(|v| v.trim_end_matches('%').parse::<f64>().ok()) else {
                eprintln!("usage: sundown light <0-100>");
                return 2;
            };
            let (b, c) = cfg.scale().to_monitor(pct / 100.0);
            let n = set_all(Some(b), Some(c));
            println!("light {pct}% (brightness {b}, contrast {c}) on {n} monitor(s)");
            if n == 0 { 1 } else { 0 }
        }
        "locate" => match location::detect() {
            Ok(f) => {
                println!("Windows location: {:.4}, {:.4} (saved to location.cache)", f.lat, f.lon);
                0
            }
            Err(e) => {
                println!("could not get location: {e}");
                1
            }
        },
        "set" => {
            let (mut b, mut c) = (None, None);
            for a in &args[1..] {
                match a.split_once('=') {
                    Some(("b", v)) | Some(("brightness", v)) => b = v.parse().ok(),
                    Some(("c", v)) | Some(("contrast", v)) => c = v.parse().ok(),
                    _ => { eprintln!("unknown argument: {a}"); return 2; }
                }
            }
            if b.is_none() && c.is_none() {
                eprintln!("usage: sundown set [b=N] [c=N]");
                return 2;
            }
            let n = set_all(b, c);
            println!("updated {n} monitor(s)");
            if n == 0 { 1 } else { 0 }
        }
        "install" => install(),
        _ => {
            eprintln!("usage: sundown [status | report | light N | set b=N c=N | locate | install]   (no arguments = tray app)");
            2
        }
    }
}

/// Copy the app (and its settings) to the per-user Programs folder, add it to
/// the Start menu, point "start with Windows" there, and start it from there.
fn install() -> i32 {
    let Ok(local) = std::env::var("LOCALAPPDATA") else {
        eprintln!("LOCALAPPDATA is not set");
        return 1;
    };
    let target_dir = PathBuf::from(local).join("Programs").join("Sundown");
    let target = target_dir.join("sundown.exe");
    let source_dir = config::dir();
    if source_dir == target_dir {
        println!("already running from {}", target_dir.display());
        return 0;
    }
    if let Err(e) = std::fs::create_dir_all(&target_dir) {
        eprintln!("cannot create {}: {e}", target_dir.display());
        return 1;
    }

    // Close a running copy so its exe can be replaced.
    unsafe {
        let class = platform::shell::wide(tray::WND_CLASS);
        for _ in 0..30 {
            let h = FindWindowW(class.as_ptr(), std::ptr::null());
            if h.is_null() {
                break;
            }
            PostMessageW(h, WM_CLOSE, 0, 0);
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    std::thread::sleep(Duration::from_millis(300));

    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(e) => {
            eprintln!("can't find this program's path: {e}");
            return 1;
        }
    };
    if let Err(e) = std::fs::copy(&exe, &target) {
        eprintln!("cannot copy to {}: {e}", target.display());
        return 1;
    }
    // settings.json was written by Settings::load() above if it was missing.
    for f in ["settings.json", "location.cache"] {
        let (from, to) = (source_dir.join(f), target_dir.join(f));
        if from.exists() && !to.exists() {
            // Not fatal: the app recreates both (defaults, and a fresh location lookup).
            if let Err(e) = std::fs::copy(&from, &to) {
                eprintln!("warning: couldn't copy {f}: {e}");
            }
        }
    }
    // No Start menu entry yet means a first install: then also start with
    // Windows, which is what keeps the evening fade working. Reinstalls keep
    // whatever was chosen in Settings.
    let first_install = platform::shell::start_menu_entry().is_some_and(|l| !l.exists());
    if let Err(e) = platform::shell::add_to_start_menu(&target) {
        eprintln!("warning: couldn't add Sundown to the Start menu: {e}");
    }
    let autostart = first_install || startup::command().is_some();
    if autostart {
        if let Err(e) = startup::set_for(Some(&target)) {
            eprintln!("warning: couldn't set start with Windows: {e}");
        }
    }
    match platform::shell::launch_detached(&target) {
        Ok(()) => {
            println!("installed to {}, added to the Start menu", target_dir.display());
            println!("started it from there{}", if autostart { "; it starts with Windows" } else { "" });
            0
        }
        Err(e) => {
            eprintln!("installed to {}, but could not start it: {e}", target_dir.display());
            1
        }
    }
}
