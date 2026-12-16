//! The left-click panel window: positioning, opening glide, mouse and keyboard.
//! Geometry lives in `layout`, drawing in `paint`; behaviour goes to the app as
//! [`Action`]s, so this module only translates input.

mod layout;
mod paint;

use std::cell::RefCell;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::app::{self, Action, LineAction};
use crate::draw::{style_popup, Fonts, Frame, R};
use crate::platform::shell::wide;
use layout::{layout, Hit, Page, PRESETS};

const WM_MOUSELEAVE: u32 = 0x02A3;
const GLIDE_TIMER: usize = 7;
const GLIDE_MS: f64 = 900.0;
/// Don't reopen on the same click that closed the panel by deactivating it.
const REOPEN_GUARD_MS: u32 = 250;
/// Steps of the fade start / length buttons, in minutes.
const FADE_STEP: i32 = 15;

struct Panel {
    hwnd: HWND,
    dpi: u32,
    page: Page,
    hover: Hit,
    drag: Option<(Hit, f64)>,
    hidden_at: u32,
    opened_at: u32,
}

thread_local! {
    static PANEL: RefCell<Panel> = const {
        RefCell::new(Panel { hwnd: null_mut(), dpi: 96, page: Page::Main, hover: Hit::None, drag: None, hidden_at: 0, opened_at: 0 })
    };
}

fn get<R>(f: impl FnOnce(&Panel) -> R) -> R {
    PANEL.with(|p| f(&p.borrow()))
}

fn set(f: impl FnOnce(&mut Panel)) {
    PANEL.with(|p| f(&mut p.borrow_mut()));
}

fn invalidate() {
    let hwnd = get(|p| p.hwnd);
    if !hwnd.is_null() {
        unsafe { InvalidateRect(hwnd, null(), 0) };
    }
}

/// Open the panel above the tray, or close it if it is open.
pub fn toggle() {
    let (hwnd, hidden_at) = get(|p| (p.hwnd, p.hidden_at));
    unsafe {
        if !hwnd.is_null() && IsWindowVisible(hwnd) != 0 {
            hide();
        } else if GetTickCount().wrapping_sub(hidden_at) >= REOPEN_GUARD_MS {
            show();
        }
    }
}

pub fn show() {
    let hwnd = window();
    unsafe {
        let mut pt: POINT = zeroed();
        GetCursorPos(&mut pt);
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut mi);
        let (mut dpi, mut unused) = (96u32, 96u32);
        GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dpi, &mut unused);
        let l = layout(dpi);
        let margin = (12.0 * l.s) as i32;
        set(|p| {
            p.dpi = dpi;
            p.page = Page::Main;
            p.hover = Hit::None;
            p.drag = None;
            p.opened_at = GetTickCount();
        });
        let (x, y) = (mi.rcWork.right - l.w - margin, mi.rcWork.bottom - l.h - margin);
        SetWindowPos(hwnd, HWND_TOPMOST, x, y, l.w, l.h, SWP_SHOWWINDOW);
        SetForegroundWindow(hwnd);
        SetTimer(hwnd, GLIDE_TIMER, 15, None);
        InvalidateRect(hwnd, null(), 0);
    }
}

pub fn hide() {
    let hwnd = get(|p| p.hwnd);
    unsafe {
        if !hwnd.is_null() && IsWindowVisible(hwnd) != 0 {
            ShowWindow(hwnd, SW_HIDE);
            set(|p| p.hidden_at = GetTickCount());
        }
    }
}

/// Redraw if open (after the app's state changed).
pub fn refresh() {
    let hwnd = get(|p| p.hwnd);
    if !hwnd.is_null() && unsafe { IsWindowVisible(hwnd) } != 0 {
        invalidate();
    }
}

fn window() -> HWND {
    let existing = get(|p| p.hwnd);
    if !existing.is_null() {
        return existing;
    }
    unsafe {
        let hinst = GetModuleHandleW(null());
        let class = wide("SundownPanel");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hinst,
            lpszClassName: class.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..zeroed()
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST, class.as_ptr(), wide("Sundown").as_ptr(), WS_POPUP,
            0, 0, 10, 10, null_mut(), null_mut(), hinst, null(),
        );
        style_popup(hwnd);
        set(|p| p.hwnd = hwnd);
        hwnd
    }
}

unsafe fn paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    if let Some(view) = app::with(|a| a.view()) {
        let (dpi, ui) = get(|p| {
            let t = if p.opened_at == 0 { 1.0 } else { (GetTickCount().wrapping_sub(p.opened_at) as f64 / GLIDE_MS).min(1.0) };
            (p.dpi, paint::Ui { page: p.page, hover: p.hover, drag: p.drag, glide: 1.0 - (1.0 - t).powi(3) })
        });
        let l = layout(dpi);
        let mut frame = Frame::new(hdc, l.w, l.h);
        let fonts = Fonts::new(l.s);
        paint::page(&mut frame, &fonts, &l, &view, &ui);
        frame.present(hdc);
    }
    EndPaint(hwnd, &ps);
}

fn go_to(page: Page) {
    set(|p| {
        p.page = page;
        p.hover = Hit::None;
        p.opened_at = 0; // no glide when coming back
    });
    invalidate();
}

fn slider_action(h: Hit, v: f64) -> Action {
    match h {
        Hit::DayLevel => Action::DayLevel(v),
        Hit::NightLevel => Action::NightLevel(v),
        _ => Action::Light(v),
    }
}

fn drag_to(h: Hit, track: R, x: f64) {
    let v = crate::light::snap((x - track.x) / track.w, crate::tray::NUDGE);
    set(|p| p.drag = Some((h, v)));
    app::act(slider_action(h, v));
    invalidate();
}

fn click(h: Hit) {
    match h {
        Hit::Preset(i) => app::act(Action::Light(PRESETS[i].1)),
        Hit::Auto => app::act(Action::ToggleAuto),
        Hit::AutoLine => match app::with(|a| a.view().line_action) {
            Some(LineAction::Resume) => app::act(Action::Resume),
            Some(LineAction::OpenLocationSettings) => {
                hide();
                app::act(Action::OpenLocationSettings);
            }
            _ => app::act(Action::ToggleAuto),
        },
        Hit::OpenSettings => go_to(Page::Settings),
        Hit::Back => go_to(Page::Main),
        Hit::FadeStartMinus => app::act(Action::FadeStart(-FADE_STEP)),
        Hit::FadeStartPlus => app::act(Action::FadeStart(FADE_STEP)),
        Hit::FadeLengthMinus => app::act(Action::FadeLength(-FADE_STEP)),
        Hit::FadeLengthPlus => app::act(Action::FadeLength(FADE_STEP)),
        Hit::Autostart => app::act(Action::ToggleAutostart),
        Hit::Close => hide(),
        Hit::Exit => {
            hide();
            crate::tray::quit();
        }
        Hit::None | Hit::Light | Hit::DayLevel | Hit::NightLevel => {}
    }
    invalidate();
}

fn point(lp: LPARAM) -> (f64, f64) {
    ((lp & 0xFFFF) as i16 as f64, ((lp >> 16) & 0xFFFF) as i16 as f64)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (dpi, page, drag) = get(|p| (p.dpi, p.page, p.drag));
    let l = layout(dpi);
    match msg {
        WM_PAINT => paint(hwnd),
        WM_ERASEBKGND => return 1,
        WM_TIMER if wp == GLIDE_TIMER => {
            if GetTickCount().wrapping_sub(get(|p| p.opened_at)) as f64 > GLIDE_MS + 50.0 {
                KillTimer(hwnd, GLIDE_TIMER);
            }
            invalidate();
        }
        WM_ACTIVATE if (wp & 0xFFFF) as u32 == WA_INACTIVE => hide(),
        WM_KEYDOWN if wp as u16 == VK_ESCAPE => {
            if page == Page::Settings { go_to(Page::Main) } else { hide() }
        }
        WM_MOUSEMOVE => {
            let (x, y) = point(lp);
            if let Some((h, _)) = drag {
                drag_to(h, l.track(h), x);
            } else {
                let h = l.hit(page, x, y);
                if get(|p| p.hover) != h {
                    set(|p| p.hover = h);
                    let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    TrackMouseEvent(&mut tme);
                    invalidate();
                }
            }
        }
        WM_MOUSELEAVE => {
            set(|p| p.hover = Hit::None);
            invalidate();
        }
        WM_LBUTTONDOWN => {
            let (x, y) = point(lp);
            let h = l.hit(page, x, y);
            if h.is_slider() {
                SetCapture(hwnd);
                drag_to(h, l.track(h), x);
            }
        }
        WM_LBUTTONUP => {
            let (x, y) = point(lp);
            if let Some((h, _)) = drag {
                set(|p| p.drag = None);
                ReleaseCapture();
                if h != Hit::Light {
                    app::act(Action::SaveSettings);
                }
                invalidate();
            } else {
                click(l.hit(page, x, y));
            }
        }
        WM_MOUSEWHEEL if page == Page::Main => {
            let up = ((wp >> 16) & 0xFFFF) as i16 > 0;
            app::act(Action::Nudge(if up { crate::tray::NUDGE } else { -crate::tray::NUDGE }));
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}
