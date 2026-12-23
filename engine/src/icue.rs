//! Corsair devices through iCUE's C SDK, loaded at run time: without it the game starts all the same.
use std::ffi::{c_char, c_void};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use vice_lights_core::effects::{CLEAR, Led, Rgba};

use crate::rig::{self, Backend, Choice};
use crate::win::{self, Library};

const DLL: &str = "iCUESDK.x64_2019.dll";
const PROGRAM: &str = "iCUE.exe";
const CLOSED: u32 = 1;
const CONNECTED: u32 = 6;
const ALL_DEVICES: i32 = -1;

static SESSION: AtomicU32 = AtomicU32::new(0);

#[repr(C)]
#[derive(Clone, Copy)]
struct DeviceInfo {
    kind: u32,
    id: [c_char; 128],
    serial: [c_char; 128],
    model: [c_char; 128],
    leds: i32,
    channels: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Position {
    id: u32,
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Color {
    id: u32,
    rgba: [u8; 4],
}

/// Called on one of the SDK's threads; the state is the first field of the event.
extern "C" fn on_state(_: *mut c_void, event: *const u32) {
    if !event.is_null() {
        SESSION.store(unsafe { *event }, Ordering::SeqCst);
    }
}

struct Device {
    id: [c_char; 128],
    /// The ids of its lights, in the order of `leds`.
    ids: Vec<u32>,
}

pub struct ICue {
    disconnect: unsafe extern "C" fn() -> u32,
    set: unsafe extern "C" fn(*const c_char, i32, *const Color) -> u32,
    devices: Vec<Device>,
    all: Vec<rig::Device>,
    leds: Vec<Led>,
}

/// Where the SDK can lie: in a folder of its own beside the plugin, so no loader takes it for a mod, or where
/// the settings program puts it.
fn places() -> Vec<PathBuf> {
    let beside = [win::this_file(), win::program_file()].into_iter().filter_map(|p| Some(p.parent()?.join("ViceLights")));
    let runner = win::program_file();
    let runner = runner.parent().into_iter().flat_map(|p| ["plugins", "mods"].map(|d| p.join(d).join("ViceLights")));
    let own = std::env::var_os("VICE_LIGHTS_HOME").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("ViceLights")));
    beside.chain(runner).chain(own).map(|p| p.join(DLL)).collect()
}

/// Where iCUE is installed, as Windows' list of programs has it.
fn installed() -> Option<PathBuf> {
    win::installed().into_iter().find(|folder| folder.join(PROGRAM).is_file())
}

/// Starts iCUE in the background, as Windows does at sign-in. False when it runs already or is not installed.
pub fn start() -> Result<bool, String> {
    let Some(folder) = installed().filter(|_| !win::runs(PROGRAM)) else { return Ok(false) };
    let launcher = Some(folder.join("iCUE Launcher.exe")).filter(|p| p.is_file()).unwrap_or(folder.join(PROGRAM));
    let started = win::launch(&launcher, "--autorun", &folder);
    started.map(|_| true).map_err(|_| "iCUE could not be started. Open it yourself.".into())
}

impl ICue {
    pub fn connect(choice: &Choice, stop: &dyn Fn() -> bool) -> Result<Self, String> {
        let path = places().into_iter().find(|p| p.is_file()).ok_or(format!("{DLL} is not there"))?;
        let lib = Library::load(&path).ok_or(format!("{} does not load", path.display()))?;
        let missing = || "the iCUE SDK is not the expected version".to_string();
        type Connect = unsafe extern "C" fn(extern "C" fn(*mut c_void, *const u32), *mut c_void) -> u32;
        type Devices = unsafe extern "C" fn(*const i32, i32, *mut DeviceInfo, *mut i32) -> u32;
        type Positions = unsafe extern "C" fn(*const c_char, i32, *mut Position, *mut i32) -> u32;
        let (connect, devices, positions): (Connect, Devices, Positions) = unsafe {
            (
                lib.get(c"CorsairConnect").ok_or_else(missing)?,
                lib.get(c"CorsairGetDevices").ok_or_else(missing)?,
                lib.get(c"CorsairGetLedPositions").ok_or_else(missing)?,
            )
        };
        let mut icue = unsafe {
            Self {
                disconnect: lib.get(c"CorsairDisconnect").ok_or_else(missing)?,
                set: lib.get(c"CorsairSetLedColors").ok_or_else(missing)?,
                devices: vec![],
                all: vec![],
                leds: vec![],
            }
        };
        SESSION.store(0, Ordering::SeqCst);
        let err = unsafe { connect(on_state, std::ptr::null_mut()) };
        if err != 0 {
            return Err(format!("iCUE refused the connection (error {err})"));
        }
        // From here on dropping `icue` disconnects.
        let since = Instant::now();
        while SESSION.load(Ordering::SeqCst) != CONNECTED {
            if stop() || since.elapsed() > Duration::from_secs(5) {
                return Err("iCUE does not answer. Is it open, with SDK control allowed in its settings?".into());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let mut found = vec![unsafe { std::mem::zeroed::<DeviceInfo>() }; 64];
        let mut count = 0;
        let err = unsafe { devices(&ALL_DEVICES, found.len() as i32, found.as_mut_ptr(), &mut count) };
        if err != 0 {
            return Err(format!("iCUE does not list its devices (error {err})"));
        }
        for d in &found[..count.clamp(0, 64) as usize] {
            let model: String = d.model.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
            let mut at = vec![Position::default(); 512];
            let mut n = 0;
            if unsafe { positions(d.id.as_ptr(), at.len() as i32, at.as_mut_ptr(), &mut n) } != 0 || n <= 0 {
                continue;
            }
            at.truncate(n as usize);
            let Some(found) = choice.device("iCUE", model, at.len(), &icue.all) else { continue };
            icue.all.push(found.clone());
            if !found.on {
                continue;
            }
            // From 0 to 1 across the device; one that has no width or height lies at 0.
            let span = |f: fn(&Position) -> f64| {
                let (low, high) = at.iter().map(f).fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(v), h.max(v)));
                (low, if high > low { high - low } else { 1.0 })
            };
            let ((left, width), (top, height)) = (span(|p| p.x), span(|p| p.y));
            let device = icue.devices.len();
            icue.leds.extend(at.iter().map(|p| Led { x: (p.x - left) / width, y: (p.y - top) / height, device }));
            icue.devices.push(Device { id: d.id, ids: at.iter().map(|p| p.id).collect() });
        }
        if icue.all.is_empty() { Err("iCUE has no device with lights".into()) } else { Ok(icue) }
    }
}

impl Backend for ICue {
    fn name(&self) -> &'static str {
        "iCUE"
    }

    fn leds(&self) -> Vec<Led> {
        self.leds.clone()
    }

    fn describe(&self) -> Vec<rig::Device> {
        self.all.clone()
    }

    /// False when a device did not take its colours: unplugged, or iCUE restarted.
    fn show(&mut self, colors: &[Rgba]) -> bool {
        let mut rest = colors.iter();
        self.devices.iter().all(|d| {
            let colors: Vec<Color> = d.ids.iter().zip(rest.by_ref()).map(|(&id, &rgba)| Color { id, rgba }).collect();
            unsafe { (self.set)(d.id.as_ptr(), colors.len() as i32, colors.as_ptr()) == 0 }
        })
    }
}

impl Drop for ICue {
    fn drop(&mut self) {
        self.show(&vec![CLEAR; self.leds.len()]);
        unsafe { (self.disconnect)() };
        // The SDK reports the end on its own thread. Wait for it: the plugin may be unloaded right after.
        let since = Instant::now();
        while SESSION.load(Ordering::SeqCst) != CLOSED && since.elapsed() < Duration::from_secs(1) {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_installed_icue_is_found_with_its_program() {
        let found = super::installed(); // depends on this computer, so only what must hold everywhere
        println!("iCUE: {found:?}");
        assert!(found.is_none_or(|p| p.join(super::PROGRAM).is_file()));
    }
}
