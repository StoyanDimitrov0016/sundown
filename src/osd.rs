//! The small popup shown when a keyboard shortcut changes the light, like the
//! Windows volume popup: bottom centre of the screen, gone after a moment,
//! never takes focus.

use std::cell::Cell;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::draw::*;
use crate::icon::MenuIcon;
use crate::platform::shell::wide;

const HIDE_TIMER: usize = 1;
const SHOW_MS: u32 = 1600;

thread_local! {
    static HWND_: Cell<HWND> = const { Cell::new(null_mut()) };
    static DPI: Cell<u32> = const { Cell::new(96) };
    static CONTENT: std::cell::RefCell<(Option<f64>, String)> = const { std::cell::RefCell::new((None, String::new())) };
}

fn size(dpi: u32) -> (i32, i32, f64) {
    let s = dpi as f64 / 96.0;
    ((300.0 * s) as i32, (64.0 * s) as i32, s)
}

fn window() -> HWND {
    let h = HWND_.with(Cell::get);
    if !h.is_null() {
        return h;
    }
    unsafe {
        let hinst = GetModuleHandleW(null());
        let class = wide("SundownOsd");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst, lpszClassName: class.as_ptr(), ..zeroed() };
        RegisterClassW(&wc);
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, class.as_ptr(), null(), WS_POPUP,
            0, 0, 10, 10, null_mut(), null_mut(), hinst, null(),
        );
        style_popup(h);
        HWND_.with(|c| c.set(h));
        h
    }
}

/// Show (or update) the popup: the light level and a short label.
pub fn show(light: Option<f64>, label: &str) {
    CONTENT.with(|c| *c.borrow_mut() = (light, label.to_string()));
    let h = window();
    unsafe {
        style_popup(h); // the theme may have changed since it was created
        let mut pt: POINT = zeroed();
        GetCursorPos(&mut pt);
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut mi);
        let (mut dx, mut dy) = (96u32, 96u32);
        GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        DPI.with(|d| d.set(dx));
        let (w, hh, s) = size(dx);
        let x = (mi.rcWork.left + mi.rcWork.right - w) / 2;
        let y = mi.rcWork.bottom - hh - (24.0 * s) as i32;
        SetWindowPos(h, HWND_TOPMOST, x, y, w, hh, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        InvalidateRect(h, null(), 0);
        SetTimer(h, HIDE_TIMER, SHOW_MS, None);
    }
}

unsafe fn paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    let (w, h, s) = size(DPI.with(Cell::get));
    let (light, label) = CONTENT.with(|c| c.borrow().clone());
    let mut f = Frame::new(hdc, w, h);
    let fonts = Fonts::new(s);
    let isz = (22.0 * s).round();
    let pad = 16.0 * s;
    let text_x = pad + isz + 12.0 * s;
    let top = R { x: text_x, y: 10.0 * s, w: w as f64 - text_x - pad, h: 22.0 * s };
    {
        let mut c = f.canvas();
        c.fill(pal().bg);
        let icon = if light.unwrap_or(1.0) < 0.15 { MenuIcon::Night } else { MenuIcon::Day };
        c.icon(icon, pad, (h as f64 - isz) / 2.0, isz);
        if let Some(v) = light {
            let track = R { x: text_x, y: 44.0 * s, w: top.w, h: 4.0 * s };
            c.rrect(track, track.h / 2.0, pal().line);
            c.rrect(R { w: (track.w * v).max(track.h), ..track }, track.h / 2.0, pal().accent);
        }
    }
    text(f.dc, fonts.body, &label, top, pal().text, DT_LEFT);
    let pct = light.map_or("no monitor".into(), |v| format!("{}%", (v * 100.0).round()));
    text(f.dc, fonts.body, &pct, top, pal().subtext, DT_RIGHT);
    f.present(hdc);
    EndPaint(hwnd, &ps);
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint(hwnd);
            0
        }
        WM_ERASEBKGND => 1,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_TIMER if wp == HIDE_TIMER => {
            KillTimer(hwnd, HIDE_TIMER);
            ShowWindow(hwnd, SW_HIDE);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
