//! The key in the game: the menu's.
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use vice_lights_engine::config::Store;
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

/// Windows' number for a key by its name, None for "none" or a name that is not known.
fn code(name: &str) -> Option<i32> {
    let name = name.trim().to_lowercase().replace([' ', '_', '-'], "");
    let named = [("pause", 0x13), ("home", 0x24), ("end", 0x23), ("insert", 0x2D), ("delete", 0x2E), ("pageup", 0x21), ("pagedown", 0x22), ("scrolllock", 0x91)];
    if let Some((_, code)) = named.iter().find(|n| n.0 == name) {
        return Some(*code);
    }
    if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse().ok()).filter(|n| (1..=24).contains(n)) {
        return Some(0x6F + n);
    }
    if let Some(n) = name.strip_prefix("numpad").or(name.strip_prefix("num")).and_then(|n| n.parse().ok()).filter(|n| (0..=9).contains(n)) {
        return Some(0x60 + n);
    }
    match name.as_bytes() {
        [c] if c.is_ascii_alphanumeric() => Some(c.to_ascii_uppercase().into()),
        _ => None,
    }
}

/// Ctrl, Shift and Alt, as Windows numbers them.
const HELD: [(&str, i32); 3] = [("ctrl", 0x11), ("shift", 0x10), ("alt", 0x12)];

/// A key with what is held with it: "f9", "Alt+F1", "ctrl+shift+page up". Alt+F4 closes the game and is no key here.
fn combination(name: &str) -> Option<(i32, Vec<i32>)> {
    let mut parts: Vec<&str> = name.split('+').map(str::trim).collect();
    let key = code(parts.pop()?)?;
    let held: Option<Vec<i32>> = parts.iter().map(|p| HELD.iter().find(|h| h.0 == p.to_lowercase() || (h.0 == "ctrl" && p.eq_ignore_ascii_case("control"))).map(|h| h.1)).collect();
    held.filter(|held| !(key == 0x73 && held.contains(&0x12))).map(|held| (key, held))
}

/// Watches the menu's key on a thread of its own. Asking Windows for a key took up to 62 ms in the game,
/// where other mods hook that call, and the game stood still for as long.
pub struct Keys {
    pressed: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Keys {
    pub fn watch(store: Arc<Store>) -> Self {
        let (pressed, stop) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (flag, end) = (pressed.clone(), stop.clone());
        let thread = thread::spawn(move || {
            let mut key = Key::default();
            while !end.load(Ordering::SeqCst) {
                if key.pressed(store.get()["menu_key"].as_str().unwrap_or_default()) {
                    flag.store(true, Ordering::SeqCst);
                }
                thread::sleep(Duration::from_millis(10));
            }
        });
        Self { pressed, stop, thread: Some(thread) }
    }

    /// Whether it was pressed since the last call. Never waits.
    pub fn take(&self) -> bool {
        self.pressed.swap(false, Ordering::SeqCst)
    }
}

impl Drop for Keys {
    /// The thread's code goes with the plugin, so it must have ended before.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.thread.take().map(JoinHandle::join);
    }
}

#[derive(Default)]
struct Key {
    name: String,
    code: Option<(i32, Vec<i32>)>,
    down: bool,
}

impl Key {
    /// Whether it was pressed just now, while the game is in front.
    fn pressed(&mut self, name: &str) -> bool {
        if self.name != name {
            (self.name, self.code) = (name.into(), combination(name));
        }
        let Some((code, held)) = &self.code else { return false };
        // What is held with it must be down. Other keys do not matter: Shift is held to run
        let down = std::iter::once(code).chain(held).all(|key| unsafe { GetAsyncKeyState(*key) } < 0);
        self.went_down(down) && in_front()
    }

    /// Whether it is down now and was not before. The release has to be noted as well, or it only works once.
    fn went_down(&mut self, down: bool) -> bool {
        let was = std::mem::replace(&mut self.down, down);
        down && !was
    }
}

/// The bit of Ctrl, Shift or Alt, left or right one, 0 for any other key.
pub fn held_bit(key: u32) -> u8 {
    match key {
        0x11 | 0xA2 | 0xA3 => 1,
        0x10 | 0xA0 | 0xA1 => 2,
        0x12 | 0xA4 | 0xA5 => 4,
        _ => 0,
    }
}

/// A key by its name as ViceHook's events tell it: its number, and the bits of what is held with it.
pub fn by_events(name: &str) -> Option<(u32, u8)> {
    combination(name).map(|(code, held)| (code as u32, held.iter().fold(0, |all, key| all | held_bit(*key as u32))))
}

pub fn in_front() -> bool {
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut process)) };
    process == std::process::id()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_key_works_every_time_and_once_a_press() {
        let mut key = super::Key::default();
        assert_eq!([false, true, true, false, false, true, false, true].map(|down| key.went_down(down)), [false, true, false, false, false, true, false, true]);
    }

    #[test]
    fn keys_go_by_their_names() {
        let all = ["pause", "Scroll Lock", "F1", "f24", "p", "7"].map(super::code);
        assert_eq!(all, [Some(0x13), Some(0x91), Some(0x70), Some(0x87), Some(0x50), Some(0x37)]);
        assert_eq!(["none", "", "F25", "f0", "ü"].map(super::code), [None; 5]);
        let all = ["Alt+F1", "ctrl + shift + Page Up", "Num 5", "control+m", "end"].map(super::combination);
        assert_eq!(all, [Some((0x70, vec![0x12])), Some((0x21, vec![0x11, 0x10])), Some((0x65, vec![])), Some((0x4D, vec![0x11])), Some((0x23, vec![]))]);
        assert_eq!((super::by_events("shift+f1"), super::by_events("f9"), super::held_bit(0xA0)), (Some((0x70, 2)), Some((0x78, 0)), 2));
        assert_eq!(["alt+f4", "alt+", "win+f1", "alt"].map(super::combination), [None, None, None, None]);
    }
}
