//! Sends itself real mouse events and tells what `mouse` makes of them, without the game. The mouse stands
//! still for a second meanwhile.
//!
//!     cargo run -p vice-lights-plugin --example mousetest
#[path = "../src/mouse.rs"]
mod mouse;
mod key {
    /// In the game: whether its window is in front.
    pub fn in_front() -> bool {
        true
    }
}

use std::sync::atomic::Ordering::SeqCst;
use std::thread::sleep;
use std::time::Duration;

use windows::Win32::UI::Input::{GetRegisteredRawInputDevices, RAWINPUTDEVICE, RIDEV_INPUTSINK, RegisterRawInputDevices};
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, HWND_MESSAGE};
use windows::core::w;
use windows::Win32::UI::Input::KeyboardAndMouse::{INPUT, INPUT_0, INPUT_MOUSE, MOUSE_EVENT_FLAGS, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput};

fn send(dx: i32, dy: i32, data: i32, flags: MOUSE_EVENT_FLAGS) {
    let input = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: flags, ..Default::default() } } };
    unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
    sleep(Duration::from_millis(30));
}

/// Whether this process has asked for the raw mouse, by whom and how.
fn raw() -> Option<(isize, u32)> {
    let mut all = [RAWINPUTDEVICE::default(); 8];
    let mut count = 8;
    let n = unsafe { GetRegisteredRawInputDevices(Some(all.as_mut_ptr()), &mut count, size_of::<RAWINPUTDEVICE>() as u32) };
    all.iter().take(n as usize).find(|d| (d.usUsagePage, d.usUsage) == (1, 2)).map(|d| (d.hwndTarget.0 as isize, d.dwFlags.0))
}

fn main() {
    // as a runner does it: a window that gets the raw mouse, also from behind
    let window = unsafe { CreateWindowExW(Default::default(), w!("STATIC"), None, Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None) }.unwrap();
    unsafe { RegisterRawInputDevices(&[RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: RIDEV_INPUTSINK, hwndTarget: window }], size_of::<RAWINPUTDEVICE>() as u32) }.unwrap();
    let before = raw();
    mouse::MADE_TOO.store(true, SeqCst);
    let mouse = mouse::Mouse::watch();
    mouse.take(true);
    sleep(Duration::from_millis(200));
    mouse.take(true);
    let open = raw();
    (0..5).for_each(|_| send(4, 0, 0, MOUSEEVENTF_MOVE));
    let m = mouse.take(true);
    println!("right:  x {:.4} y {:.4} wheel {} left {}", m.x, m.y, m.wheel, m.left);
    (0..5).for_each(|_| send(0, 4, 0, MOUSEEVENTF_MOVE));
    let m = mouse.take(true);
    println!("down:   x {:.4} y {:.4} wheel {} left {}", m.x, m.y, m.wheel, m.left);
    send(0, 0, -120, MOUSEEVENTF_WHEEL);
    send(0, 0, 0, MOUSEEVENTF_LEFTDOWN);
    send(0, 0, 0, MOUSEEVENTF_LEFTUP);
    let m = mouse.take(true);
    println!("others: x {:.4} y {:.4} wheel {} left {} right {}", m.x, m.y, m.wheel, m.left, m.right);
    mouse.take(false);
    sleep(Duration::from_millis(100));
    println!("raw mouse: before {before:?}, menu open {open:?}, after {:?}", raw());
    assert!(before.is_some() && open.is_none() && raw() == before);
}
