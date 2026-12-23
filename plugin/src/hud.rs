//! A short word on the game's screen: "Lights: Ambilight". Only with a loader that can draw.
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use vice_lights_engine::lock;

use crate::menu;
use crate::vise::{Draw, Handle, Host, Host4, OK};

const SHOWN: Duration = Duration::from_millis(2500);

static NOTICE: Mutex<Option<(String, Instant)>> = Mutex::new(None);

/// A place on the overlay. Dropping it gives the place back.
pub struct Hud {
    host: Host,
    handle: Handle,
    unregister: extern "C" fn(*mut c_void, Handle) -> i32,
}

impl Hud {
    /// # Safety
    /// `host` is the loader's table and `size` the size it states.
    pub unsafe fn of(host: *const Host, size: u32) -> Option<Self> {
        if (size as usize) < size_of::<Host4>() {
            return None; // an older loader
        }
        let table = unsafe { &*host.cast::<Host4>() };
        let mut handle = Handle::default();
        let ok = table.host.has("overlay_draw") && (table.register_hud)(table.host.ctx, draw, std::ptr::null_mut(), &mut handle) == OK;
        ok.then_some(Self { host: table.host, handle, unregister: table.unregister_hud })
    }
}

impl Drop for Hud {
    fn drop(&mut self) {
        (self.unregister)(self.host.ctx, self.handle);
    }
}

pub fn show(text: String) {
    *lock(&NOTICE) = Some((text, Instant::now()));
}

/// Runs on the thread that draws: never wait here.
extern "C" fn draw(_: *mut c_void, d: *const Draw) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // What ABI 1.4 has is always there; the menu asks for the rest itself
        if d.is_null() || (unsafe { (*d).size } as usize) < std::mem::offset_of!(Draw, text_px) {
            return;
        }
        let d = unsafe { &*d };
        // A copy: the game's thread must not wait while this is drawn
        let view = menu::VIEW.try_lock().ok().and_then(|view| view.clone());
        if let Some(view) = &view {
            menu::draw(d, view);
        }
        let Ok(notice) = NOTICE.try_lock() else { return };
        let Some((text, _)) = notice.as_ref().filter(|(_, at)| at.elapsed() < SHOWN) else { return };
        let (mut w, mut h) = (0.0, 0.0);
        (d.measure)(d.ctx, text.as_str().into(), 1.0, &mut w, &mut h);
        (d.rect)(d.ctx, 24.0, 24.0, w + 28.0, h + 16.0, 0.06, 0.04, 0.08, 0.85, 6.0);
        (d.text)(d.ctx, 38.0, 32.0, text.as_str().into(), 1.0, 1.0, 1.0, 1.0, 1.0, 0);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vise::Str;

    static DRAWN: Mutex<Vec<String>> = Mutex::new(vec![]);
    static PLACES: Mutex<i32> = Mutex::new(0);

    extern "C" fn capability(_: *mut c_void, _: Str, there: *mut i32) -> i32 {
        unsafe { *there = 1 };
        OK
    }
    extern "C" fn register(_: *mut c_void, _: crate::vise::Hud, _: *mut c_void, handle: *mut Handle) -> i32 {
        unsafe { *handle = Handle { id: 7, generation: 1 } };
        *lock(&PLACES) += 1;
        OK
    }
    extern "C" fn unregister(_: *mut c_void, handle: Handle) -> i32 {
        assert_eq!(handle.id, 7);
        *lock(&PLACES) -= 1;
        OK
    }
    extern "C" fn rect(_: *mut c_void, _: f32, _: f32, w: f32, _: f32, _: f32, _: f32, _: f32, a: f32, _: f32) {
        assert_eq!((w, a), (128.0, 0.85));
    }
    extern "C" fn text(_: *mut c_void, _: f32, _: f32, t: Str, _: f32, _: f32, _: f32, _: f32, _: f32, _: i32) {
        lock(&DRAWN).push(String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(t.data, t.len) }).into());
    }
    extern "C" fn measure(_: *mut c_void, _: Str, _: f32, w: *mut f32, h: *mut f32) {
        unsafe { (*w, *h) = (100.0, 14.0) };
    }

    #[test]
    fn a_word_is_drawn_for_a_moment_and_an_older_loader_is_left_alone() {
        // Only the entries used are filled in; the rest is never called.
        let mut table = std::mem::MaybeUninit::<Host4>::zeroed();
        let mut paper = std::mem::MaybeUninit::<Draw>::zeroed();
        unsafe {
            let (t, d) = (table.as_mut_ptr(), paper.as_mut_ptr());
            (&raw mut (*t).host.query_capability).write(capability);
            (&raw mut (*t).register_hud).write(register);
            (&raw mut (*t).unregister_hud).write(unregister);
            (&raw mut (*d).size).write(size_of::<Draw>() as u32);
            (&raw mut (*d).rect).write(rect);
            (&raw mut (*d).text).write(text);
            (&raw mut (*d).measure).write(measure);
            // The function pointers that are not used must still be some
            for f in [&raw mut (*t).host.log as *mut *const c_void, &raw mut (*t).host.register_tick as *mut _, &raw mut (*t).host.unregister_tick as *mut _,
                &raw mut (*t).host.invoke_native as *mut _, &raw mut (*t).host.resolve_native_name as *mut _] {
                f.write(capability as *const c_void);
            }
            assert!(Hud::of(t.cast(), size_of::<Host>() as u32).is_none());
            let hud = Hud::of(t.cast(), size_of::<Host4>() as u32).unwrap();
            draw(std::ptr::null_mut(), d);
            assert!(lock(&DRAWN).is_empty());
            show("Lights: Ambilight".into());
            draw(std::ptr::null_mut(), d);
            draw(std::ptr::null_mut(), std::ptr::null());
            assert_eq!(*lock(&DRAWN), ["Lights: Ambilight"]);
            drop(hud);
        }
        assert_eq!(*lock(&PLACES), 0);
    }
}
