//! The resident part: a hidden window that owns the tray icon, the right-click
//! menu, the shortcuts and the timers, and routes their messages to the app.
//! Idle cost is one blocked message loop and one blocked worker thread.

use std::cell::Cell;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::HBITMAP;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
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
const TIMER_ID: usize = 1;
/// Often enough that the evening fade moves in imperceptible single steps.
const TICK_MS: u32 = 15_000;
/// One shortcut press / wheel notch moves the light this much.
pub const NUDGE: f64 = 0.05;

const ID_OPEN: usize = 10;
const ID_AUTOSTART: usize = 11;
const ID_EXIT: usize = 12;
const ID_REPORT: usize = 13;

static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
/// Result handed from the location thread to the window thread.
static LOCATION_RESULT: Mutex<Option<Result<Fix, String>>> = Mutex::new(None);

thread_local! {
    static HWND_: Cell<HWND> = const { Cell::new(null_mut()) };
    static ICON: Cell<HICON> = const { Cell::new(null_mut()) };
    /// A shortcut changed the light: show the popup once the monitor has it.
    static OSD_PENDING: Cell<bool> = const { Cell::new(false) };
    static MENU_ICONS: Cell<[HBITMAP; 2]> = const { Cell::new([null_mut(); 2]) };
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
        TASKBAR_CREATED.store(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()), Ordering::Relaxed);
        MENU_ICONS.with(|m| m.set([icon::menu_bitmap(MenuIcon::Settings), icon::menu_bitmap(MenuIcon::Exit)]));

        let post = |msg: u32| {
            let h = hwnd as isize;
            move || { PostMessageW(h as HWND, msg, 0, 0); }
        };
        let state = Arc::new(Mutex::new(State { busy: true, ..State::default() }));
        let worker = monitor::spawn(state.clone(), post(WM_MONITOR));
        app::init(App::new(worker.clone(), state, post(WM_CHANGED)));
        app::with(|a| {
            let keys = hotkeys::register(hwnd, &a.settings().hotkeys);
            a.set_hotkeys(keys);
            a.tick();
        });
        // The worker was just started and cannot have stopped yet.
        let _ = worker.send(Cmd::Refresh);
        update_icon(NIM_ADD);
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

fn update_icon(op: u32) {
    let Some(tip) = app::with(|a| a.tooltip()) else { return };
    let icon = ICON.with(|i| {
        if i.get().is_null() {
            i.set(icon::app_icon());
        }
        i.get()
    });
    unsafe {
        let mut nid: NOTIFYICONDATAW = zeroed();
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = HWND_.with(Cell::get);
        nid.uID = 1;
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY;
        nid.hIcon = icon;
        let tip: Vec<u16> = tip.encode_utf16().take(nid.szTip.len() - 1).collect();
        nid.szTip[..tip.len()].copy_from_slice(&tip);
        if Shell_NotifyIconW(op, &nid) == 0 && op == NIM_MODIFY {
            Shell_NotifyIconW(NIM_ADD, &nid);
        }
    }
}

fn remove_icon() {
    unsafe {
        let mut nid: NOTIFYICONDATAW = zeroed();
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = HWND_.with(Cell::get);
        nid.uID = 1;
        Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

/// The right-click menu. The panel has everything else.
fn show_menu(hwnd: HWND) {
    let [open_icon, exit_icon] = MENU_ICONS.with(Cell::get);
    let cmd = unsafe {
        let m = CreatePopupMenu();
        let add = |flags: u32, id: usize, text: &str, bmp: HBITMAP| {
            AppendMenuW(m, flags, id, wide(text).as_ptr());
            if !bmp.is_null() {
                let mut mii: MENUITEMINFOW = zeroed();
                mii.cbSize = size_of::<MENUITEMINFOW>() as u32;
                mii.fMask = MIIM_BITMAP;
                mii.hbmpItem = bmp;
                SetMenuItemInfoW(m, id as u32, 0, &mii);
            }
        };
        add(MF_STRING, ID_OPEN, "Open Sundown", open_icon);
        SetMenuDefaultItem(m, ID_OPEN as u32, 0);
        let checked = if startup::enabled() { MF_CHECKED } else { 0 };
        add(MF_STRING | checked, ID_AUTOSTART, "Open when Windows starts", null_mut());
        add(MF_SEPARATOR, 0, "", null_mut());
        add(MF_STRING, ID_REPORT, "Diagnostic report", null_mut());
        add(MF_STRING, ID_EXIT, "Exit", exit_icon);

        let mut pt: POINT = zeroed();
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, pt.x, pt.y, 0, hwnd, null());
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(m);
        cmd as usize
    };
    match cmd {
        ID_OPEN => panel::show(),
        ID_AUTOSTART => app::act(Action::ToggleAutostart),
        ID_REPORT => app::act(Action::Report),
        ID_EXIT => quit(),
        _ => {}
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
    update_icon(NIM_MODIFY);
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
        WM_HOTKEY => {
            if let Some(k) = Hotkey::from_id(wp) {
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
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_POWERBROADCAST => {
            if wp as u32 == PBT_APMRESUMEAUTOMATIC {
                app::with(App::wake);
            }
            1
        }
        WM_DESTROY => {
            remove_icon();
            PostQuitMessage(0);
            0
        }
        m if m != 0 && m == TASKBAR_CREATED.load(Ordering::Relaxed) => {
            update_icon(NIM_ADD); // Explorer restarted: put the icon back
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
