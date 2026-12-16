//! Everything the app asks of Windows, behind small purpose-named APIs.
//!
//! The rest of the program (settings, schedule, light scale, app state,
//! problems) is plain Rust that never calls the OS; it is tested on its own.
//! Windows details (handles, registry keys, WinRT, DDC/CI) stay in here.
//! The windows themselves (tray, panel, popup, drawing) use Win32 directly
//! because drawing them *is* their job.

pub mod clock;
pub mod hotkeys;
pub mod location;
pub mod monitor;
pub mod shell;
pub mod startup;
pub mod theme;
