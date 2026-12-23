//! What the lights do right now, from the plugin in the game to the settings page: a piece of memory both see.
use std::sync::atomic::{AtomicU32, Ordering, fence};

use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::System::Memory::*;
use windows::core::w;

const SIZE: usize = 64 << 10;
const NAME: windows::core::PCWSTR = w!("Local\\ViceLights-status");

pub struct Board {
    map: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
}
unsafe impl Send for Board {}

impl Board {
    fn new(map: HANDLE, access: FILE_MAP) -> Option<Self> {
        let view = unsafe { MapViewOfFile(map, access, 0, 0, SIZE) };
        let board = Self { map, view };
        (!board.view.Value.is_null()).then_some(board)
    }

    pub fn create() -> Option<Self> {
        Self::new(unsafe { CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, SIZE as u32, NAME) }.ok()?, FILE_MAP_WRITE)
    }

    /// Changes, length, then the text. An odd number of changes means it is being written.
    fn parts(&self) -> (&AtomicU32, &AtomicU32, *mut u8) {
        let at = self.view.Value.cast::<u32>();
        unsafe { (AtomicU32::from_ptr(at), AtomicU32::from_ptr(at.add(1)), at.add(2).cast()) }
    }

    pub fn write(&self, text: &str) {
        let (changes, length, body) = self.parts();
        if text.len() > SIZE - 8 {
            return;
        }
        let n = changes.load(Ordering::Relaxed) | 1;
        changes.store(n, Ordering::Relaxed);
        fence(Ordering::Release);
        unsafe { std::ptr::copy_nonoverlapping(text.as_ptr(), body, text.len()) };
        length.store(text.len() as u32, Ordering::Relaxed);
        changes.store(n.wrapping_add(1), Ordering::Release);
    }

    pub fn read() -> Option<String> {
        let board = Self::new(unsafe { OpenFileMappingW(FILE_MAP_READ.0, false, NAME) }.ok()?, FILE_MAP_READ)?;
        let (changes, length, body) = board.parts();
        (0..50).find_map(|_| {
            let before = changes.load(Ordering::Acquire);
            let n = (length.load(Ordering::Relaxed) as usize).min(SIZE - 8);
            let mut text = vec![0; n];
            unsafe { std::ptr::copy_nonoverlapping(body, text.as_mut_ptr(), n) };
            fence(Ordering::Acquire);
            if before % 2 == 0 && before > 0 && changes.load(Ordering::Relaxed) == before {
                return String::from_utf8(text).ok();
            }
            std::thread::yield_now();
            None
        })
    }
}

impl Drop for Board {
    fn drop(&mut self) {
        unsafe {
            if !self.view.Value.is_null() {
                let _ = UnmapViewOfFile(self.view);
            }
            let _ = CloseHandle(self.map);
        }
    }
}
