//! Everything between the pure effects and the real lights. The plugin in the game and the settings
//! program both run this, never at the same time: see `run`.
#![recursion_limit = "512"] // the defaults are one large json!
pub mod audio;
pub mod board;
pub mod chroma;
pub mod config;
pub mod dualsense;
pub mod ha;
pub mod hue;
pub mod icue;
pub mod machine;
pub mod openrgb;
pub mod rig;
pub mod room;
pub mod run;
pub mod screen;
pub mod share;
pub mod tools;
pub mod usb;
pub mod web;
pub mod win;

use std::sync::{Mutex, MutexGuard};

/// A thread that failed must not take the others with it.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
