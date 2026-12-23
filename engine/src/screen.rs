//! Looks at the screen for the ambilight: a few coarse cells of colour, a few times a second. Nothing is
//! kept and nothing leaves this file but those cells.
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread::JoinHandle;
use std::time::Duration;

use vice_lights_core::effects::Grid;
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::core::BOOL;

use crate::audio::Switch;
use crate::lock;

const WIDTH: i32 = 16;
const HEIGHT: i32 = 9;

/// Every screen as left, top, width, height: the main one first, the others from left to right.
pub fn screens() -> Vec<[i32; 4]> {
    extern "system" fn one(_: HMONITOR, _: HDC, rect: *mut RECT, out: LPARAM) -> BOOL {
        let (r, out) = unsafe { (*rect, &mut *(out.0 as *mut Vec<[i32; 4]>)) };
        out.push([r.left, r.top, r.right - r.left, r.bottom - r.top]);
        true.into()
    }
    let mut found: Vec<[i32; 4]> = vec![];
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(one), LPARAM(&raw mut found as isize)) };
    found.sort_by_key(|s| ((s[0], s[1]) != (0, 0), s[0], s[1]));
    found
}

/// Screen number `screen` of `screens()`, as rows of colours.
fn grab(screen: usize) -> Option<Grid> {
    let known = screens();
    let [left, top, wide, high] = *known.get(screen).or(known.first())?;
    let mut pixels = [0u8; (WIDTH * HEIGHT * 4) as usize];
    let done = unsafe {
        let desktop = GetDC(None);
        let memory = CreateCompatibleDC(Some(desktop));
        let bitmap = CreateCompatibleBitmap(desktop, WIDTH, HEIGHT);
        let before = SelectObject(memory, bitmap.into());
        SetStretchBltMode(memory, HALFTONE); // every cell is the average of its part of the screen
        let copied = StretchBlt(memory, 0, 0, WIDTH, HEIGHT, Some(desktop), left, top, wide, high, SRCCOPY).as_bool();
        SelectObject(memory, before);
        let mut header = BITMAPINFO::default();
        header.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: WIDTH, biHeight: -HEIGHT, biPlanes: 1, biBitCount: 32, ..Default::default()
        };
        let read = GetDIBits(memory, bitmap, 0, HEIGHT as u32, Some(pixels.as_mut_ptr().cast()), &mut header, DIB_RGB_COLORS);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
        ReleaseDC(None, desktop);
        copied && read == HEIGHT
    };
    done.then(|| pixels.chunks((WIDTH * 4) as usize).map(|row| row.chunks(4).map(|p| [p[2], p[1], p[0]]).collect()).collect())
}

#[derive(Default)]
struct Shared {
    switch: Switch,
    screen: AtomicUsize,
    grid: Mutex<Option<Grid>>,
    problem: Mutex<String>,
}

/// Reads the screen only while it is wanted.
pub struct Watcher {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Watcher {
    pub fn start() -> Self {
        let shared = Arc::new(Shared::default());
        let s = shared.clone();
        let thread = std::thread::spawn(move || {
            while !s.switch.stopped() {
                if !s.switch.wait() {
                    *lock(&s.grid) = None;
                    continue;
                }
                let grid = grab(s.screen.load(Ordering::Relaxed));
                *lock(&s.problem) = if grid.is_some() { String::new() } else { "The screen cannot be read.".into() };
                // about five pictures a second: reading the screen is the costly part
                let pause = if grid.is_some() { Duration::from_millis(170) } else { Duration::from_secs(5) };
                *lock(&s.grid) = grid;
                s.switch.rest(pause);
            }
        });
        Self { shared, thread: Some(thread) }
    }

    pub fn want(&self, on: bool, screen: usize) {
        self.shared.screen.store(screen, Ordering::Relaxed);
        self.shared.switch.set(on);
    }

    pub fn grid(&self) -> Option<Grid> {
        lock(&self.shared.grid).clone()
    }

    pub fn problem(&self) -> String {
        lock(&self.shared.problem).clone()
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.shared.switch.stop();
        let _ = self.thread.take().map(JoinHandle::join);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_main_screen_can_be_read() {
        let screens = super::screens();
        if !screens.is_empty() {
            assert_eq!(screens[0][..2], [0, 0]);
            let grid = super::grab(0).expect("a picture");
            assert_eq!((grid.len(), grid[0].len()), (9, 16));
        }
    }
}
