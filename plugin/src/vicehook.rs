//! ViceHook's own functions, where its ViceHook.dll is loaded, also beside VISE: keys and controller
//! as the game gets them, and keeping them from the game while the menu is open (sdk/inc/main.h of
//! github.com/0x000NULL/vicehook). bwcon's HUD Meters reads its keys the same way.
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, AtomicU16, AtomicUsize, Ordering};

use crate::key;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::core::{PCSTR, s, w};

/// A controller as ViceHook reports it: the buttons as XInput numbers them.
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Pad {
    pub buttons: u16,
    pub lt: u8,
    pub rt: u8,
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
}

/// What to keep from the game: the keyboard, and the controller's D-pad with A and B. The mouse is `mouse`'s.
pub const BLOCK_ALL: u32 = 1 | 2;

/// key, repeats, scan code, extended, with Alt, was down before, is up now
type KeyHandler = extern "C" fn(u32, u16, u8, i32, i32, i32, i32);

/// A key that went down: its number, whether it is only repeated because it is held, and what is held with
/// it, as `key::HELD` counts.
pub type Down = (u32, bool, u8);

/// Keys that went down since they were last taken.
static KEYS: Mutex<Vec<Down>> = Mutex::new(vec![]);
/// Ctrl, Shift and Alt that are down, by the same events: while the menu keeps the keyboard from the game,
/// Windows says of every key that it is up.
static HELD: AtomicU8 = AtomicU8::new(0);
/// The controller's buttons that are down, as its key events tell.
static BUTTONS: AtomicU16 = AtomicU16::new(0);

/// ViceHook's getPadState, for the key handler: there it is allowed to ask, whatever thread the plugin ticks on.
static PAD: AtomicUsize = AtomicUsize::new(0);

/// ViceHook's getPadKind, and what it said last: 1 Xbox, 2 PlayStation, 3 another one.
static KIND: AtomicUsize = AtomicUsize::new(0);
static SAID: AtomicU8 = AtomicU8::new(0);

/// A button of the controller as a key (VK_GAMEPAD_A and so on), as XInput numbers it.
fn button(key: u32) -> Option<u16> {
    const BITS: [u16; 16] = [0x1000, 0x2000, 0x4000, 0x8000, 0x0200, 0x0100, 0, 0, 0x0001, 0x0002, 0x0004, 0x0008, 0x0010, 0x0020, 0x0040, 0x0080];
    BITS.get(key.checked_sub(0xC3)? as usize).copied().filter(|bit| *bit != 0)
}

/// Runs on the game's script thread: never waits.
extern "C" fn on_key(key: u32, _: u16, _: u8, _: i32, _: i32, was_down: i32, is_up: i32) {
    if let Some(bit) = button(key) {
        if is_up != 0 { BUTTONS.fetch_and(!bit, Ordering::SeqCst) } else { BUTTONS.fetch_or(bit, Ordering::SeqCst) };
    }
    // The release of a button does not always come, as when input is kept from the game that moment: a button
    // would stay down for good, and the two that open the menu never go down again. So with every event the
    // controller itself is asked, where ViceHook answers.
    let read = PAD.load(Ordering::SeqCst);
    if read != 0 {
        let read: extern "C" fn(*mut Pad) -> i32 = unsafe { std::mem::transmute(read) };
        let mut pad = Pad::default();
        if read(&mut pad) != 0 {
            BUTTONS.store(pad.buttons, Ordering::SeqCst);
        }
    }
    let held = key::held_bit(key);
    if held != 0 {
        if is_up != 0 { HELD.fetch_and(!held, Ordering::SeqCst) } else { HELD.fetch_or(held, Ordering::SeqCst) };
    }
    if button(key).is_some() {
        let kind = KIND.load(Ordering::SeqCst);
        if kind != 0 {
            let kind: extern "C" fn() -> i32 = unsafe { std::mem::transmute(kind) };
            SAID.store(kind().clamp(0, 3) as u8, Ordering::SeqCst);
        }
    } else if is_up == 0
        && let Ok(mut keys) = KEYS.try_lock()
        && keys.len() < 64
    {
        keys.push((key, was_down != 0, HELD.load(Ordering::SeqCst)));
    }
}

/// What ViceHook tells by itself, so that nobody has to ask the game again and again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// The stars.
    Wanted(i64),
    Vehicle(bool),
    Died,
    /// Another figure of the player, or alive again.
    Spawned,
}

const EVENTS: [PCSTR; 5] = [s!("wanted_changed"), s!("entered_vehicle"), s!("left_vehicle"), s!("player_died"), s!("player_spawned")];
static TOLD: Mutex<Vec<Event>> = Mutex::new(vec![]);

fn event(name: &[u8], json: &[u8]) -> Option<Event> {
    Some(match name {
        b"wanted_changed" => Event::Wanted(serde_json::from_slice::<serde_json::Value>(json).ok()?["level"].as_i64()?),
        b"entered_vehicle" => Event::Vehicle(true),
        b"left_vehicle" => Event::Vehicle(false),
        b"player_died" => Event::Died,
        b"player_spawned" => Event::Spawned,
        _ => return None,
    })
}

/// Runs on the game's script thread. The two texts are only valid during the call.
extern "C" fn on_event(name: *const std::ffi::c_char, json: *const std::ffi::c_char, _: *mut std::ffi::c_void) {
    if name.is_null() || json.is_null() {
        return;
    }
    let (name, json) = unsafe { (std::ffi::CStr::from_ptr(name), std::ffi::CStr::from_ptr(json)) };
    // The lock is only ever held to take the list out, so this waits for nothing
    if let Some(event) = event(name.to_bytes(), json.to_bytes())
        && let Ok(mut told) = TOLD.lock()
        && told.len() < 64
    {
        told.push(event);
    }
}

type EventHandler = extern "C" fn(*const std::ffi::c_char, *const std::ffi::c_char, *mut std::ffi::c_void);
type Subscribe = extern "C" fn(windows::Win32::Foundation::HMODULE, PCSTR, EventHandler, *mut std::ffi::c_void) -> i32;

/// ViceHook's list of its plugins: how many, the name of one, and the milliseconds of a frame it takes.
type Plugins = (extern "C" fn() -> i32, extern "C" fn(i32, *mut u8, i32, *mut u32) -> i32, extern "C" fn(i32, *mut f32) -> f32);

pub struct ViceHook {
    plugins: Option<Plugins>,
    pad: Option<extern "C" fn(*mut Pad) -> i32>,
    block: Option<extern "C" fn(u32)>,
    notify: Option<extern "C" fn(*const std::ffi::c_char)>,
    unregister: Option<extern "C" fn(KeyHandler)>,
    /// The events asked for, and how to end that. None: this ViceHook has none (before 0.12), or not all of them.
    events: Option<(extern "C" fn(i32) -> i32, [i32; 5])>,
}

impl ViceHook {
    /// None while no ViceHook.dll is loaded, or one that has no keys for plugins.
    pub fn find() -> Option<Self> {
        unsafe {
            let module = GetModuleHandleW(w!("ViceHook.dll")).ok()?;
            let get = |name: PCSTR| GetProcAddress(module, name).map(|f| f as *const ());
            let register: extern "C" fn(KeyHandler) = std::mem::transmute(get(s!("keyboardHandlerRegister"))?);
            let plugins = match (get(s!("getPluginCount")), get(s!("getPluginInfo")), get(s!("getPluginTime"))) {
                (Some(count), Some(info), Some(time)) => Some((std::mem::transmute(count), std::mem::transmute(info), std::mem::transmute(time))),
                _ => None,
            };
            let events = match (get(s!("eventSubscribe")), get(s!("eventUnsubscribe"))) {
                (Some(subscribe), Some(unsubscribe)) => {
                    let (subscribe, unsubscribe): (Subscribe, extern "C" fn(i32) -> i32) = (std::mem::transmute(subscribe), std::mem::transmute(unsubscribe));
                    let ids = EVENTS.map(|name| subscribe(vice_lights_engine::win::this_module(), name, on_event, std::ptr::null_mut()));
                    if ids.iter().all(|id| *id > 0) {
                        Some((unsubscribe, ids))
                    } else {
                        ids.into_iter().filter(|id| *id > 0).for_each(|id| _ = unsubscribe(id));
                        None
                    }
                }
                _ => None,
            };
            let found = Self {
                events,
                plugins,
                pad: get(s!("getPadState")).map(|f| std::mem::transmute(f)),
                block: get(s!("blockGameInput")).map(|f| std::mem::transmute(f)),
                notify: get(s!("showNotification")).map(|f| std::mem::transmute(f)),
                unregister: Some(std::mem::transmute(get(s!("keyboardHandlerUnregister"))?)),
            };
            BUTTONS.store(0, Ordering::SeqCst);
            PAD.store(found.pad.map_or(0, |read| read as usize), Ordering::SeqCst);
            KIND.store(get(s!("getPadKind")).map_or(0, |f| f as usize), Ordering::SeqCst);
            register(on_key);
            Some(found)
        }
    }

    /// Its plugins that are loaded, each with the milliseconds of a frame it takes: usually, over about a
    /// second, and the most in one frame of the last two seconds. ViceHook counts that itself.
    pub fn plugins(&self) -> Vec<(String, f32, f32)> {
        let Some((count, info, time)) = self.plugins else { return vec![] };
        (0..count().clamp(0, 64)).filter_map(|i| {
            let (mut name, mut error, mut most) = ([0u8; 128], 0u32, 0f32);
            let length = info(i, name.as_mut_ptr(), name.len() as i32, &mut error);
            let usual = time(i, &mut most);
            (length > 0 && error == 0 && usual >= 0.0).then(|| (String::from_utf8_lossy(&name[..(length as usize).min(name.len())]).trim_end_matches('\0').to_string(), usual, most))
        }).collect()
    }

    /// Whether the controller used last is a PlayStation one.
    pub fn playstation(&self) -> bool {
        SAID.load(Ordering::SeqCst) == 2
    }

    /// Whether it tells of the stars, vehicles and the player's figure by itself.
    pub fn tells(&self) -> bool {
        self.events.is_some()
    }

    /// What it told since the last call.
    pub fn events(&self) -> Vec<Event> {
        TOLD.try_lock().map(|mut told| std::mem::take(&mut *told)).unwrap_or_default()
    }

    /// What it can do, for the log.
    pub fn about(&self) -> String {
        format!("ViceHook (controller: {}, keeps input from the game: {}, tells events: {})", self.pad.is_some(), self.block.is_some(), self.tells())
    }

    pub fn keys(&self) -> Vec<Down> {
        KEYS.try_lock().map(|mut keys| std::mem::take(&mut *keys)).unwrap_or_default()
    }

    /// The buttons from the key events, and sticks and the rest where ViceHook tells them to this thread.
    pub fn pad(&self) -> Pad {
        let mut pad = Pad::default();
        if self.pad.is_some_and(|read| read(&mut pad) != 0) {
            BUTTONS.store(pad.buttons, Ordering::SeqCst); // the controller itself knows best
            return pad;
        }
        Pad { buttons: BUTTONS.load(Ordering::SeqCst), ..Pad::default() }
    }

    /// A message in the corner of the screen for a few seconds, as other mods show theirs. Whether it could.
    pub fn notify(&self, text: &str) -> bool {
        match (self.notify, std::ffi::CString::new(text)) {
            (Some(notify), Ok(text)) => {
                notify(text.as_ptr());
                true
            }
            _ => false,
        }
    }

    /// Keeps input from the game for this frame.
    pub fn block(&self, what: u32) {
        if let Some(block) = self.block {
            block(what);
        }
    }
}

impl Drop for ViceHook {
    fn drop(&mut self) {
        if let Some(unregister) = self.unregister {
            unregister(on_key);
        }
        if let Some((unsubscribe, ids)) = self.events {
            ids.into_iter().for_each(|id| _ = unsubscribe(id));
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn events_are_read() {
        use super::{Event, event};
        let all = [(&b"wanted_changed"[..], &br#"{"level":3,"was":1}"#[..]), (b"wanted_changed", b"{}"), (b"entered_vehicle", b"{}"), (b"left_vehicle", b"null"), (b"player_died", b"{}"), (b"save_done", b"{}")];
        assert_eq!(all.map(|(name, json)| event(name, json)), [Some(Event::Wanted(3)), None, Some(Event::Vehicle(true)), Some(Event::Vehicle(false)), Some(Event::Died), None]);
    }

    #[test]
    fn the_controller_s_keys_are_its_buttons() {
        let all = [0xC3, 0xC4, 0xC7, 0xC8, 0xCB, 0xCE, 0xD1, 0xD2, 0xC9, 0x41, 0xD3].map(super::button);
        assert_eq!(all, [Some(0x1000), Some(0x2000), Some(0x0200), Some(0x0100), Some(1), Some(8), Some(0x40), Some(0x80), None, None, None]);
        assert_eq!(size_of::<super::Pad>(), 12);
    }
}
