//! The mouse while the menu is open: its moves, clicks and wheel, kept from the game. ViceHook tells the mouse
//! too, but with Windows scaled to 150 % it mixes two kinds of pixels: the first move put its pointer into a
//! corner of the screen, where no click meets anything.
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering::SeqCst};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
use windows::Win32::UI::Input::{GetRegisteredRawInputDevices, RAWINPUTDEVICE, RIDEV_REMOVE, RegisterRawInputDevices};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::key;

/// What the mouse did since it was last asked: the way it went, in parts of the game's window, the notches of
/// the wheel (up is more), and the buttons that went down.
#[derive(Clone, Copy, Default)]
pub struct Moves {
    pub x: f32,
    pub y: f32,
    pub wheel: i32,
    pub left: bool,
    pub right: bool,
}

/// The way in pixels, and the wheel, 120 a notch.
static WAY: [AtomicI32; 3] = [const { AtomicI32::new(0) }; 3];
/// The buttons that went down since, and those whose release is not the game's business either: 1 left, 2 right.
static DOWN: AtomicU32 = AtomicU32::new(0);
static KEPT: AtomicU32 = AtomicU32::new(0);
/// The game's window.
static SIZE: [AtomicI32; 2] = [const { AtomicI32::new(1) }; 2];

/// Moves made by a program count as well: for examples/mousetest.rs.
pub static MADE_TOO: AtomicBool = AtomicBool::new(false);

pub struct Mouse {
    wanted: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Mouse {
    pub fn watch() -> Self {
        let (wanted, stop) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (want, end) = (wanted.clone(), stop.clone());
        Self { wanted, stop, thread: Some(thread::spawn(move || run(&want, &end))) }
    }

    /// `open`: the menu is. Only then is the mouse looked at, and kept from the game. Never waits.
    pub fn take(&self, open: bool) -> Moves {
        let was = self.wanted.swap(open, SeqCst);
        let [x, y, wheel] = [0, 1, 2].map(|i| if i == 2 { WAY[2].load(SeqCst) / 120 } else { WAY[i].swap(0, SeqCst) });
        WAY[2].fetch_sub(wheel * 120, SeqCst); // what is less than a notch stays
        let down = DOWN.swap(0, SeqCst);
        if !(open && was) {
            WAY[2].store(0, SeqCst);
            return Moves::default();
        }
        let part = |way: i32, i: usize| way as f32 / SIZE[i].load(SeqCst).max(1) as f32;
        Moves { x: part(x, 0), y: part(y, 1), wheel, left: down & 1 != 0, right: down & 2 != 0 }
    }
}

impl Drop for Mouse {
    /// The thread's code goes with the plugin, so it must have ended before.
    fn drop(&mut self) {
        self.stop.store(true, SeqCst);
        let _ = self.thread.take().map(JoinHandle::join);
    }
}

/// The mouse as this process has asked Windows for its raw data. Runners turn the camera by that, past every
/// hook, so while the menu is open the order is taken back.
fn raw_mouse() -> Option<RAWINPUTDEVICE> {
    let size = size_of::<RAWINPUTDEVICE>() as u32;
    let mut count = 0;
    unsafe { GetRegisteredRawInputDevices(None, &mut count, size) };
    let mut all = vec![RAWINPUTDEVICE::default(); count as usize + 4];
    count = all.len() as u32;
    let found = unsafe { GetRegisteredRawInputDevices(Some(all.as_mut_ptr()), &mut count, size) };
    all.truncate(if found == u32::MAX { 0 } else { found as usize });
    all.into_iter().find(|d| (d.usUsagePage, d.usUsage) == (1, 2))
}

fn order(device: RAWINPUTDEVICE) {
    let _ = unsafe { RegisterRawInputDevices(&[device], size_of::<RAWINPUTDEVICE>() as u32) };
}

/// Puts the order back as it was, unless somebody has placed a new one meanwhile.
fn give_back(taken: &mut Option<RAWINPUTDEVICE>) {
    if let Some(device) = taken.take()
        && raw_mouse().is_none()
    {
        order(device);
    }
}

fn run(wanted: &AtomicBool, stop: &AtomicBool) {
    // real pixels, for the cursor as well as for the moves
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let mut hook: Option<HHOOK> = None;
    let mut taken: Option<RAWINPUTDEVICE> = None;
    while !stop.load(SeqCst) {
        match (wanted.load(SeqCst), hook) {
            (true, None) => {
                let mut r = RECT::default();
                if unsafe { GetClientRect(GetForegroundWindow(), &mut r) }.is_ok() {
                    SIZE[0].store(r.right, SeqCst);
                    SIZE[1].store(r.bottom, SeqCst);
                }
                hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), None, 0) }.ok();
            }
            (false, Some(h)) => {
                let _ = unsafe { UnhookWindowsHookEx(h) };
                hook = None;
                give_back(&mut taken);
            }
            _ => {}
        }
        // Looked at again and again: a runner may place the order anew while the menu is open
        if hook.is_some()
            && let Some(device) = raw_mouse()
        {
            order(RAWINPUTDEVICE { dwFlags: RIDEV_REMOVE, hwndTarget: HWND::default(), ..device });
            taken = Some(device);
        }
        if hook.is_none() {
            thread::sleep(Duration::from_millis(15));
            continue;
        }
        // Windows calls the hook on this thread, while it waits for messages
        unsafe {
            MsgWaitForMultipleObjectsEx(None, 15, QS_ALLINPUT, MWMO_NONE);
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {}
        }
    }
    if let Some(h) = hook {
        let _ = unsafe { UnhookWindowsHookEx(h) };
    }
    give_back(&mut taken);
}

unsafe extern "system" fn on_mouse(code: i32, what: WPARAM, data: LPARAM) -> LRESULT {
    let pass = || unsafe { CallNextHookEx(None, code, what, data) };
    if code != HC_ACTION as i32 {
        return pass();
    }
    let m = unsafe { &*(data.0 as *const MSLLHOOKSTRUCT) };
    let what = what.0 as u32;
    let button = match what {
        WM_LBUTTONDOWN | WM_LBUTTONUP => 1,
        WM_RBUTTONDOWN | WM_RBUTTONUP => 2,
        _ => 0,
    };
    if matches!(what, WM_LBUTTONUP | WM_RBUTTONUP) {
        return if KEPT.fetch_and(!button, SeqCst) & button != 0 { LRESULT(1) } else { pass() };
    }
    if !key::in_front() {
        return pass();
    }
    match what {
        WM_MOUSEMOVE => {
            let mut cursor = POINT::default();
            // Windows calls a hook in the program's own kind of pixels, whatever this thread asked for before,
            // but tells the move in real ones
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
            // a move some program made is no move of the hand
            if (m.flags & LLMHF_INJECTED != 0 && !MADE_TOO.load(SeqCst)) || unsafe { GetCursorPos(&mut cursor) }.is_err() {
                return pass();
            }
            // The cursor itself stays where it is, so each move tells its way from there
            WAY[0].fetch_add(m.pt.x - cursor.x, SeqCst);
            WAY[1].fetch_add(m.pt.y - cursor.y, SeqCst);
        }
        WM_MOUSEWHEEL => {
            WAY[2].fetch_add(i32::from((m.mouseData >> 16) as u16 as i16), SeqCst);
        }
        _ if button != 0 => {
            DOWN.fetch_or(button, SeqCst);
            KEPT.fetch_or(button, SeqCst);
        }
        _ => return pass(),
    }
    LRESULT(1)
}
