//! What the PC says about itself, for PS Export Bridge: under the names a PS5's values have there. Only what Windows
//! and NVIDIA's driver tell without a program of ours. The processor's temperature and the whole PC's power need a
//! driver of their own, and AMD's and Intel's graphics cards are not asked: those are left out.
use std::ffi::{CStr, c_char, c_void};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

use serde_json::{Map, Value, json};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::GetSystemTimes;
use windows::core::HSTRING;

use crate::win;

/// The game's frames so far; the plugin counts them.
pub static FRAMES: AtomicU32 = AtomicU32::new(0);

type Device = *mut c_void;
type Ask = unsafe extern "C" fn(Device, *mut u32) -> i32;
type AskOf = unsafe extern "C" fn(Device, i32, *mut u32) -> i32;

/// NVIDIA's own library, part of every driver.
struct Nvidia {
    shutdown: unsafe extern "C" fn() -> i32,
    card: Device,
    temperature: AskOf,
    clock: AskOf,
    power: Ask,
    fan: Ask,
    name: String,
}

impl Nvidia {
    fn open() -> Option<Self> {
        // By its full path: no other file of that name gets into the game
        let library = win::Library::load(&PathBuf::from(std::env::var_os("SystemRoot")?).join("System32\\nvml.dll"))?;
        // The types are those of nvml.h
        unsafe {
            let init: unsafe extern "C" fn() -> i32 = library.get(c"nvmlInit_v2")?;
            let shutdown: unsafe extern "C" fn() -> i32 = library.get(c"nvmlShutdown")?;
            let count: unsafe extern "C" fn(*mut u32) -> i32 = library.get(c"nvmlDeviceGetCount_v2")?;
            let handle: unsafe extern "C" fn(u32, *mut Device) -> i32 = library.get(c"nvmlDeviceGetHandleByIndex_v2")?;
            let memory: unsafe extern "C" fn(Device, *mut [u64; 3]) -> i32 = library.get(c"nvmlDeviceGetMemoryInfo")?;
            let name: unsafe extern "C" fn(Device, *mut c_char, u32) -> i32 = library.get(c"nvmlDeviceGetName")?;
            let (temperature, clock) = (library.get(c"nvmlDeviceGetTemperature")?, library.get(c"nvmlDeviceGetClockInfo")?);
            let (power, fan) = (library.get(c"nvmlDeviceGetPowerUsage")?, library.get(c"nvmlDeviceGetFanSpeed")?);
            if init() != 0 {
                return None;
            }
            let mut cards = 0;
            count(&mut cards);
            let all = (0..cards).filter_map(|i| {
                let (mut card, mut size) = (std::ptr::null_mut(), [0; 3]);
                (handle(i, &mut card) == 0 && memory(card, &mut size) == 0).then_some((size[0], card))
            });
            // ponytail: of two cards the one with more memory; ask which one draws the game if that is ever the wrong one
            let Some((_, card)) = all.max_by_key(|c| c.0) else {
                shutdown();
                return None;
            };
            let mut text = [0 as c_char; 96];
            let named = name(card, text.as_mut_ptr(), text.len() as u32) == 0;
            let name = if named { CStr::from_ptr(text.as_ptr()).to_string_lossy().into_owned() } else { String::new() };
            Some(Self { shutdown, card, temperature, clock, power, fan, name })
        }
    }

    fn values(&self) -> [(&'static str, Option<Value>); 4] {
        let one = |ask: Ask| {
            let mut v = 0;
            (unsafe { ask(self.card, &mut v) } == 0).then_some(v)
        };
        let of = |ask: AskOf| {
            let mut v = 0;
            (unsafe { ask(self.card, 0, &mut v) } == 0).then_some(v)
        };
        [
            ("temperature", of(self.temperature).map(Value::from)),
            ("gpu_clock", of(self.clock).map(Value::from)),
            ("gpu_power", one(self.power).map(|mw| json!((f64::from(mw) / 100.0).round() / 10.0))),
            ("fan", one(self.fan).map(Value::from)),
        ]
    }
}

impl Drop for Nvidia {
    fn drop(&mut self) {
        unsafe { (self.shutdown)() };
    }
}

/// The time the processor's cores had nothing to do, and all of it.
fn processor() -> Option<(u64, u64)> {
    let [mut idle, mut kernel, mut user] = [FILETIME::default(); 3];
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
    let ticks = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
    Some((ticks(idle), ticks(kernel) + ticks(user))) // the kernel's time has the idle one in it
}

/// How busy the processor was between two looks, in percent.
fn load(before: (u64, u64), now: (u64, u64)) -> Option<u64> {
    let (idle, all) = (now.0.saturating_sub(before.0), now.1.saturating_sub(before.1));
    (all > 0).then(|| 100 - (idle * 100 / all).min(100))
}

pub struct Machine {
    nvidia: Option<Nvidia>,
    model: String,
    looked: (Instant, u32, Option<(u64, u64)>),
}

impl Machine {
    pub fn open() -> Self {
        let nvidia = Nvidia::open();
        let card = nvidia.as_ref().map(|n| n.name.clone()).unwrap_or_default();
        let model = [win::processor_name().unwrap_or_default(), card].into_iter().filter(|n| !n.is_empty()).collect::<Vec<_>>().join(" · ");
        Self { nvidia, model, looked: (Instant::now(), FRAMES.load(Ordering::Relaxed), processor()) }
    }

    /// The values now; the frame rate and the processor's load since the last time.
    pub fn values(&mut self) -> Map<String, Value> {
        let now = (Instant::now(), FRAMES.load(Ordering::Relaxed), processor());
        let before = std::mem::replace(&mut self.looked, now);
        let seconds = now.0.duration_since(before.0).as_secs_f64();
        let frames = now.1.wrapping_sub(before.1);
        let mut out = Map::new();
        let mut add = |name: &str, value: Option<Value>| {
            if let Some(value) = value {
                out.insert(name.into(), value);
            }
        };
        add("model", (!self.model.is_empty()).then(|| self.model.clone().into()));
        // A paused game counts none
        add("fps", (frames > 0 && seconds > 0.2).then(|| (f64::from(frames) / seconds).round().into()));
        add("cpu_load", before.2.zip(now.2).and_then(|(a, b)| load(a, b)).map(Value::from));
        add("uptime", Some((unsafe { GetTickCount64() } / 1000).into()));
        let (mut free, mut size) = (0, 0);
        let program = win::program_file();
        if let Some(folder) = program.parent()
            && unsafe { GetDiskFreeSpaceExW(&HSTRING::from(folder), Some(&mut free), Some(&mut size), None) }.is_ok()
        {
            add("free_space", Some((free / 1_000_000_000).into()));
            add("size_space", Some((size / 1_000_000_000).into()));
        }
        for (name, value) in self.nvidia.iter().flat_map(Nvidia::values) {
            add(name, value);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_pc_tells_what_it_can() {
        assert_eq!((load((10, 100), (60, 200)), load((10, 100), (10, 100))), (Some(50), None));
        let mut machine = Machine::open();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let still = machine.values();
        assert!(!still.contains_key("fps"), "{still:?}");
        assert!(still["cpu_load"].as_u64().unwrap() <= 100 && still["size_space"].as_u64() >= still["free_space"].as_u64(), "{still:?}");
        FRAMES.fetch_add(30, Ordering::Relaxed);
        std::thread::sleep(std::time::Duration::from_millis(300));
        let moving = machine.values();
        assert!((60.0..=100.0).contains(&moving["fps"].as_f64().unwrap()), "{moving:?}");
        println!("{moving:?}");
    }
}
