//! DDC/CI access to external monitors (dxva2) plus a worker thread that owns it.
//!
//! DDC/CI is slow (tens of ms per read/write), so every call happens on one
//! background thread. Commands queued while it is busy are merged, so holding a
//! hotkey down never builds up a backlog.

use std::mem::zeroed;
use std::ptr::{null, null_mut};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use windows_sys::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, GetVCPFeatureAndVCPFeatureReply, SetVCPFeature,
    PHYSICAL_MONITOR,
};
use windows_sys::Win32::Foundation::{LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};

use crate::light::LightScale;

pub const BRIGHTNESS: u8 = 0x10;
pub const CONTRAST: u8 = 0x12;

/// All physical monitors currently attached. Handles are released on drop.
pub struct Monitors {
    list: Vec<PHYSICAL_MONITOR>,
}

unsafe extern "system" fn collect(h: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> i32 {
    let v = &mut *(data as *mut Vec<HMONITOR>);
    v.push(h);
    1
}

impl Monitors {
    pub fn open() -> Self {
        let mut list = Vec::new();
        unsafe {
            let mut handles: Vec<HMONITOR> = Vec::new();
            EnumDisplayMonitors(null_mut(), null(), Some(collect), &mut handles as *mut _ as LPARAM);
            for h in handles {
                let mut n = 0u32;
                if GetNumberOfPhysicalMonitorsFromHMONITOR(h, &mut n) == 0 || n == 0 {
                    continue;
                }
                let mut arr: Vec<PHYSICAL_MONITOR> = (0..n).map(|_| zeroed()).collect();
                if GetPhysicalMonitorsFromHMONITOR(h, n, arr.as_mut_ptr()) != 0 {
                    list.extend(arr);
                }
            }
        }
        Monitors { list }
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn name(&self, i: usize) -> String {
        let d = self.list[i].szPhysicalMonitorDescription; // copy: struct is packed
        let end = d.iter().position(|&c| c == 0).unwrap_or(d.len());
        String::from_utf16_lossy(&d[..end])
    }

    /// (current, max) or None when the monitor does not answer (e.g. a laptop panel).
    pub fn get(&self, i: usize, code: u8) -> Option<(u32, u32)> {
        let (mut cur, mut max) = (0u32, 0u32);
        let ok = unsafe {
            GetVCPFeatureAndVCPFeatureReply(self.list[i].hPhysicalMonitor, code, null_mut(), &mut cur, &mut max)
        };
        (ok != 0).then_some((cur, max))
    }

    /// Write `value` and read it back, retrying a few times: DDC/CI writes
    /// occasionally fail (e.g. right after a read). Returns what the monitor
    /// really has afterwards (`value` if it can't be read back).
    pub fn write(&self, i: usize, code: u8, value: u32) -> u32 {
        let mut now = None;
        for _ in 0..3 {
            if self.set(i, code, value) {
                now = self.get(i, code).map(|(v, _)| v);
                if now == Some(value) {
                    return value;
                }
            }
            thread::sleep(Duration::from_millis(100));
        }
        now.unwrap_or(value)
    }

    pub fn set(&self, i: usize, code: u8, value: u32) -> bool {
        let ok = unsafe { SetVCPFeature(self.list[i].hPhysicalMonitor, code, value) } != 0;
        // MCCS asks hosts to wait ~50 ms after a set before the next command.
        thread::sleep(Duration::from_millis(50));
        ok
    }
}

impl Drop for Monitors {
    fn drop(&mut self) {
        if !self.list.is_empty() {
            unsafe { DestroyPhysicalMonitors(self.list.len() as u32, self.list.as_ptr()) };
        }
    }
}

pub enum Cmd {
    /// Absolute values.
    Set { b: Option<u32>, c: Option<u32> },
    /// Move to the next `delta`-sized mark on the light scale (+0.05 = next 5% up).
    Nudge { delta: f64, scale: LightScale },
    /// Re-read the monitor (e.g. after resume or after its own buttons were used).
    Refresh,
}

#[derive(Default, Clone)]
pub struct State {
    pub b: Option<u32>,
    pub c: Option<u32>,
    /// Number of monitors that answered DDC/CI on the last pass.
    pub ddc_monitors: usize,
    pub busy: bool,
}

/// Start the worker. `notify` runs on the worker thread after every pass.
pub fn spawn(state: Arc<Mutex<State>>, notify: impl Fn() + Send + 'static) -> Sender<Cmd> {
    let (tx, rx) = channel::<Cmd>();
    thread::spawn(move || {
        while let Ok(first) = rx.recv() {
            let mut cmds = vec![first];
            while let Ok(c) = rx.try_recv() {
                cmds.push(c);
            }
            crate::sync::lock(&state).busy = true;

            let mons = Monitors::open();
            // Read every monitor that speaks DDC/CI.
            let mut capable = Vec::new(); // (index, (b, bmax), (c, cmax))
            for i in 0..mons.len() {
                if let Some(b) = mons.get(i, BRIGHTNESS) {
                    let c = mons.get(i, CONTRAST).unwrap_or((50, 100));
                    capable.push((i, b, c));
                }
            }

            let mut st = crate::sync::lock(&state).clone();
            st.ddc_monitors = capable.len();
            if let Some(&(_, (b0, bmax), (c0, cmax))) = capable.first() {
                let (mut b, mut c) = (b0 as i64, c0 as i64);
                for cmd in cmds {
                    match cmd {
                        Cmd::Set { b: nb, c: nc } => {
                            if let Some(v) = nb { b = v as i64; }
                            if let Some(v) = nc { c = v as i64; }
                        }
                        Cmd::Nudge { delta, scale } => {
                            let (cb, cc) = (b.clamp(0, bmax as i64) as u32, c.clamp(0, cmax as i64) as u32);
                            let (nb, nc) = scale.to_monitor(crate::light::step(scale.light_for(cb, cc), delta));
                            b = nb as i64;
                            c = nc as i64;
                        }
                        Cmd::Refresh => {}
                    }
                }
                let b = b.clamp(0, bmax as i64) as u32;
                let c = c.clamp(0, cmax as i64) as u32;
                // Report what the first monitor really has, so a failed write
                // is visible to the autopilot and gets retried.
                let mut actual = (b, c);
                for (n, &(i, (cb, _), (cc, _))) in capable.iter().enumerate() {
                    let nb = if cb != b { mons.write(i, BRIGHTNESS, b) } else { cb };
                    let nc = if cc != c { mons.write(i, CONTRAST, c) } else { cc };
                    if n == 0 {
                        actual = (nb, nc);
                    }
                }
                st.b = Some(actual.0);
                st.c = Some(actual.1);
            } else {
                st.b = None;
                st.c = None;
            }
            st.busy = false;
            *crate::sync::lock(&state) = st;
            notify();
        }
    });
    tx
}
