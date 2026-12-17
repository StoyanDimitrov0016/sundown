//! The resident part: a hidden window that owns the timers and routes the
//! tray icon's, menu's and shortcuts' events to the app. The tray icon and its
//! menu come from the `tray-icon` crate (which also restores the icon after
//! Explorer restarts); their events are posted to this window, so everything
//! runs in one place, in order.
//! Idle cost is one blocked message loop and one blocked worker thread.

use std::cell::{Cell, RefCell};
use std::mem::zeroed;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex};

use tray_icon::menu::{CheckMenuItem, ContextMenu, Icon as MenuImage, IconMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::app::{self, Action, App};
use crate::platform::monitor::{self, Cmd, State};
use crate::platform::hotkeys::{self, Hotkey};
use crate::icon::{self, MenuIcon};
use crate::platform::location::{self, Fix};
use crate::platform::shell::wide;
use crate::platform::{startup, theme};
use crate::{osd, panel};

pub const WND_CLASS: &str = "SundownWnd";
const WM_TRAY: u32 = WM_APP + 1;
/// The monitor worker finished a pass.
const WM_MONITOR: u32 = WM_APP + 2;
const WM_LOCATION: u32 = WM_APP + 3;
/// The app's state changed: redraw.
const WM_CHANGED: u32 = WM_APP + 4;
/// Sent by a second launch: show the panel of this, the running copy.
const WM_OPEN: u32 = WM_APP + 5;
/// A shortcut was pressed; wParam is its id.
const WM_SHORTCUT: u32 = WM_APP + 6;
const TIMER_ID: usize = 1;
/// Often enough that the evening fade moves in imperceptible single steps.
const TICK_MS: u32 = 15_000;
/// The light's step: one shortcut press, and the marks the slider snaps to.
pub const NUDGE: f64 = 0.05;

// Menu item ids.
const ID_OPEN: &str = "open";
const ID_AUTOSTART: &str = "autostart";
const ID_REPORT: &str = "report";
const ID_EXIT: &str = "exit";

/// Result handed from the location thread to the window thread.
static LOCATION_RESULT: Mutex<Option<Result<Fix, String>>> = Mutex::new(None);

thread_local! {
    static HWND_: Cell<HWND> = const { Cell::new(null_mut()) };
    static TRAY: RefCell<Option<TrayIcon>> = const { RefCell::new(None) };
    /// The right-click menu and its check item, built once.
    static MENU: RefCell<Option<(Menu, CheckMenuItem)>> = const { RefCell::new(None) };
    /// A shortcut changed the light: show the popup once the monitor has it.
    static OSD_PENDING: Cell<bool> = const { Cell::new(false) };
}

/// Run the tray app; `show_panel` opens the panel once it's up.
pub fn run(show_panel: bool) {
    unsafe {
        // Crisp menu and panel at non-100% scaling.
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // Single instance: a second launch asks the running copy to show its
        // panel (letting it take the foreground) and leaves.
        CreateMutexW(null(), 0, wide("Local\\SundownTray").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let running = FindWindowW(wide(WND_CLASS).as_ptr(), null());
            if show_panel && !running.is_null() {
                AllowSetForegroundWindow(ASFW_ANY);
                PostMessageW(running, WM_OPEN, 0, 0);
            }
            return;
        }

        let hinst = GetModuleHandleW(null());
        let class = wide(WND_CLASS);
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst, lpszClassName: class.as_ptr(), ..zeroed() };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            0, class.as_ptr(), wide("Sundown").as_ptr(), WS_OVERLAPPED,
            0, 0, 0, 0, null_mut(), null_mut(), hinst, null(),
        );
        if hwnd.is_null() {
            return;
        }
        HWND_.with(|h| h.set(hwnd));
        theme::dark_menus(hwnd);
        MENU.with(|m| *m.borrow_mut() = build_menu());
        let h = hwnd as isize;
        hotkeys::listen(move |id| {
            PostMessageW(h as HWND, WM_SHORTCUT, id as WPARAM, 0);
        });
        // Clicks on the tray icon arrive on tray-icon's own window: forward them.
        let h = hwnd as isize;
        TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
            if let TrayIconEvent::Click { button, button_state: MouseButtonState::Up, .. } = e {
                let kind = if button == MouseButton::Right { WM_RBUTTONUP } else { WM_LBUTTONUP };
                PostMessageW(h as HWND, WM_TRAY, 0, kind as LPARAM);
            }
        }));

        let post = |msg: u32| {
            let h = hwnd as isize;
            move || { PostMessageW(h as HWND, msg, 0, 0); }
        };
        let state = Arc::new(Mutex::new(State { busy: true, ..State::default() }));
        let worker = monitor::spawn(state.clone(), post(WM_MONITOR));
        app::init(App::new(worker.clone(), state, post(WM_CHANGED)));
        app::with(|a| {
            let keys = hotkeys::register(&a.settings().hotkeys);
            a.set_hotkeys(keys);
            a.tick();
        });
        // The worker was just started and cannot have stopped yet.
        let _ = worker.send(Cmd::Refresh);
        add_icon();
        locate(true);
        SetTimer(hwnd, TIMER_ID, TICK_MS, None);
        if show_panel {
            panel::show();
        }

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Close the app (removes the tray icon first).
pub fn quit() {
    let hwnd = HWND_.with(Cell::get);
    if !hwnd.is_null() {
        unsafe { DestroyWindow(hwnd) };
    }
}

/// Ask Windows for the location on a background thread, if the app wants it.
fn locate(force: bool) {
    if app::with(|a| a.start_locating(force)) != Some(true) {
        return;
    }
    let hwnd = HWND_.with(Cell::get) as isize;
    std::thread::spawn(move || {
        *crate::sync::lock(&LOCATION_RESULT) = Some(location::detect());
        unsafe { PostMessageW(hwnd as HWND, WM_LOCATION, 0, 0) };
    });
}

fn add_icon() {
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16) as u32;
    // 1 = the icon's resource id, written by build.rs.
    let Ok(icon) = Icon::from_resource(1, Some((size, size))) else {
        return crate::problems::log("the app icon resource is missing");
    };
    let tray = TrayIconBuilder::new()
        .with_icon(icon)
        .with_tooltip(app::with(|a| a.tooltip()).unwrap_or_default())
        // The menu is shown by `show_menu`, owned by the dark-themed window.
        .with_menu_on_left_click(false)
        .with_menu_on_right_click(false)
        .build();
    match tray {
        Ok(t) => TRAY.with(|c| *c.borrow_mut() = Some(t)),
        Err(e) => crate::problems::log(&format!("couldn't add the tray icon: {e}")),
    }
}

fn update_tooltip() {
    let Some(tip) = app::with(|a| a.tooltip()) else { return };
    TRAY.with(|t| {
        if let Some(t) = t.borrow().as_ref() {
            let _ = t.set_tooltip(Some(tip));
        }
    });
}

/// The right-click menu. The panel has everything else.
fn build_menu() -> Option<(Menu, CheckMenuItem)> {
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16) as u32;
    let image = |k| MenuImage::from_rgba(icon::rgba(k, size), size, size).ok();
    let autostart = CheckMenuItem::with_id(ID_AUTOSTART, "Open when Windows starts", true, false, None);
    let menu = Menu::with_items(&[
        &IconMenuItem::with_id(ID_OPEN, "Open Sundown", true, image(MenuIcon::Settings), None),
        &autostart,
        &PredefinedMenuItem::separator(),
        &MenuItem::with_id(ID_REPORT, "Diagnostic report", true, None),
        &IconMenuItem::with_id(ID_EXIT, "Exit", true, image(MenuIcon::Exit), None),
    ])
    .ok()?;
    Some((menu, autostart))
}

fn show_menu(hwnd: HWND) {
    let shown = MENU.with(|m| {
        let m = m.borrow();
        let Some((menu, autostart)) = m.as_ref() else { return false };
        autostart.set_checked(startup::enabled());
        // Returns once the menu closes; the choice is queued as a MenuEvent.
        unsafe { menu.show_context_menu_for_hwnd(hwnd as isize, None) }
    });
    if !shown {
        return;
    }
    while let Ok(e) = MenuEvent::receiver().try_recv() {
        match e.id.as_ref() {
            ID_OPEN => panel::show(),
            ID_AUTOSTART => app::act(Action::ToggleAutostart),
            ID_REPORT => app::act(Action::Report),
            ID_EXIT => quit(),
            _ => {}
        }
    }
}

fn on_hotkey(key: Hotkey) {
    match key {
        Hotkey::Brighter | Hotkey::Dimmer => {
            app::act(Action::Nudge(if key == Hotkey::Brighter { NUDGE } else { -NUDGE }));
            OSD_PENDING.with(|p| p.set(true));
        }
        Hotkey::ToggleAuto => {
            app::act(Action::ToggleAuto);
            if let Some((light, on)) = app::with(|a| (a.light(), a.settings().auto)) {
                osd::show(light, if on { "Automatic switching on" } else { "Automatic switching off" });
            }
        }
    }
}

fn redraw() {
    update_tooltip();
    panel::refresh();
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TRAY => {
            match (lp & 0xFFFF) as u32 {
                WM_LBUTTONUP => panel::toggle(),
                WM_RBUTTONUP => show_menu(hwnd),
                _ => {}
            }
            0
        }
        WM_SHORTCUT => {
            if let Some(k) = hotkeys::which(wp as u32) {
                on_hotkey(k);
            }
            0
        }
        WM_TIMER => {
            locate(false);
            app::with(App::timer);
            redraw(); // keeps the tooltip and the arc current
            0
        }
        WM_LOCATION => {
            if let Some(r) = crate::sync::lock(&LOCATION_RESULT).take() {
                app::with(|a| a.located(r));
            }
            0
        }
        WM_MONITOR => {
            app::with(App::monitor_checked);
            if OSD_PENDING.with(|p| p.replace(false)) {
                osd::show(app::with(|a| a.light()).flatten(), "Light");
            }
            redraw();
            0
        }
        WM_OPEN => {
            panel::show();
            0
        }
        WM_CHANGED => {
            redraw();
            0
        }
        WM_SETTINGCHANGE => {
            theme::refresh(); // light/dark switch in Windows settings
            MENU.with(|m| *m.borrow_mut() = build_menu()); // icon colours
            panel::refresh();
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_POWERBROADCAST => {
            if wp as u32 == PBT_APMRESUMEAUTOMATIC {
                app::with(App::wake);
            }
            1
        }
        WM_DESTROY => {
            TRAY.with(|t| t.borrow_mut().take()); // removes the icon
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
