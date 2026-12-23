//! Stands in for ViceHook.dll in a test of the menu's input: it remembers the key handler, and gives the
//! controller a test sets.
//!
//!     cargo build -p vice-lights-plugin --example fakehook
//!     copy target\debug\examples\fakehook.dll <folder>\ViceHook.dll
//!     set VICE_LIGHTS_FAKE_HOOK=<folder>\ViceHook.dll
//!     cargo test -p vice-lights-plugin -- --ignored
#![allow(non_snake_case)] // the names are ViceHook's
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

type KeyHandler = extern "C" fn(u32, u16, u8, i32, i32, i32, i32);

#[repr(C)]
pub struct Pad {
    buttons: u16,
    triggers: [u8; 2],
    sticks: [i16; 4],
}

static HANDLER: AtomicUsize = AtomicUsize::new(0);
static BUTTONS: AtomicU32 = AtomicU32::new(0);
static BLOCKED: AtomicU32 = AtomicU32::new(0);

#[unsafe(no_mangle)]
pub extern "C" fn keyboardHandlerRegister(handler: KeyHandler) {
    HANDLER.store(handler as usize, Ordering::SeqCst);
}

#[unsafe(no_mangle)]
pub extern "C" fn keyboardHandlerUnregister(_: KeyHandler) {
    HANDLER.store(0, Ordering::SeqCst);
}

/// # Safety
/// `pad` is a VhPad.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn getPadState(pad: *mut Pad) -> i32 {
    unsafe { pad.write(Pad { buttons: BUTTONS.load(Ordering::SeqCst) as u16, triggers: [0; 2], sticks: [0; 4] }) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn getPluginCount() -> i32 {
    2
}

/// # Safety
/// `name` has room for `cap` bytes, `error` for one number.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn getPluginInfo(index: i32, name: *mut u8, cap: i32, error: *mut u32) -> i32 {
    let text: &[u8] = [&b"Quick.asi"[..], b"Broken.asi"][index as usize];
    unsafe {
        std::ptr::copy_nonoverlapping(text.as_ptr(), name, text.len().min(cap as usize));
        *error = if index == 1 { 126 } else { 0 };
    }
    text.len() as i32
}

/// # Safety
/// `most` has room for one number.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn getPluginTime(index: i32, most: *mut f32) -> f32 {
    unsafe { *most = 9.0 };
    if index == 0 { 1.5 } else { -1.0 }
}

static SAID: AtomicU32 = AtomicU32::new(0);

/// # Safety
/// `text` ends with a zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn showNotification(text: *const std::ffi::c_char) {
    SAID.store(unsafe { std::ffi::CStr::from_ptr(text) }.to_bytes().len() as u32, Ordering::SeqCst);
}

/// How long the last message was.
#[unsafe(no_mangle)]
pub extern "C" fn fake_said() -> u32 {
    SAID.load(Ordering::SeqCst)
}

#[unsafe(no_mangle)]
pub extern "C" fn blockGameInput(what: u32) {
    BLOCKED.fetch_or(what, Ordering::SeqCst);
}

#[unsafe(no_mangle)]
pub extern "C" fn fake_buttons(buttons: u32) {
    BUTTONS.store(buttons, Ordering::SeqCst);
}

/// What was kept from the game so far, and whether a handler is registered, as 0x100.
#[unsafe(no_mangle)]
pub extern "C" fn fake_state() -> u32 {
    BLOCKED.load(Ordering::SeqCst) | if HANDLER.load(Ordering::SeqCst) != 0 { 0x100 } else { 0 }
}

#[unsafe(no_mangle)]
pub extern "C" fn fake_key(key: u32, up: i32) {
    let handler = HANDLER.load(Ordering::SeqCst);
    if handler != 0 {
        let handler: KeyHandler = unsafe { std::mem::transmute(handler) };
        handler(key, 1, 0, 0, 0, 0, up);
    }
}
