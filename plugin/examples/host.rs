//! Stands in for the game: loads the built plugin twice, as VISE and ViceHook do side by side, and plays
//! a short story. `cargo run --release --example host -- <folder with ViceLights.asi> [mode]`
//!
//! The lights are real, but not with VICE_LIGHTS_NO_PC_LIGHTS set and VICE_LIGHTS_HOME at a folder of its own.
//!
//!     --page        plays until its input ends, for a look at the settings page as the game serves it
//!     --end <ms>    the end of a game: a window that is hidden, minimised and made anew, then closed, and the
//!                   process is gone so many milliseconds later, without a word to the plugin
use std::ffi::{CStr, c_void};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[path = "../src/vise.rs"]
#[allow(dead_code)]
mod vise;
use vice_lights_engine::win;
use vise::*;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, SW_HIDE, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE, ShowWindow, WS_EX_NOACTIVATE, WS_POPUP, WS_VISIBLE};
use windows::core::{PCWSTR, w};

static TICKERS: Mutex<Vec<(usize, Tick)>> = Mutex::new(vec![]);
/// What the game functions answer now; every other one answers 0.
static WORLD: Mutex<Vec<(&str, u64)>> = Mutex::new(vec![]);
static NAMES: Mutex<Vec<String>> = Mutex::new(vec![]);
const PED: [u64; 2] = [77, 88];
const CAR: [u64; 2] = [5, 6];

fn text(s: Str) -> String {
    String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(s.data, s.len) }).into()
}
extern "C" fn log(ctx: *mut c_void, level: i32, s: Str) {
    println!("[loader {}] {level} {}", ctx as usize, text(s));
}
extern "C" fn register(ctx: *mut c_void, f: Tick, _: *mut c_void, out: *mut Handle) -> i32 {
    TICKERS.lock().unwrap().push((ctx as usize, f));
    unsafe { *out = Handle { id: ctx as u32, generation: 1 } };
    OK
}
extern "C" fn unregister(ctx: *mut c_void, _: Handle) -> i32 {
    TICKERS.lock().unwrap().retain(|t| t.0 != ctx as usize);
    OK
}
extern "C" fn capability(_: *mut c_void, _: Str, out: *mut i32) -> i32 {
    unsafe { *out = 1 };
    OK
}
extern "C" fn invoke(_: *mut c_void, hash: u64, c: *mut NativeCall) -> i32 {
    let c = unsafe { &mut *c };
    let name = NAMES.lock().unwrap()[hash as usize - 1].clone();
    let args = &c.args[..c.arg_count as usize];
    // The number of cells each function takes, as in the script this plugin replaces
    let (cells, first): (usize, Option<[u64; 2]>) = match name.as_str() {
        "PLAYER_PED_ID" => (0, None),
        "GET_CLOCK_HOURS" | "GET_CLOCK_MINUTES" | "GET_RAIN_LEVEL" | "_GET_PLAYER_RADIO_STATION_HASH" => (0, None),
        "GET_WIND_SPEED" | "GET_SNOW_LEVEL" | "IS_SCREEN_FADED_OUT" | "IS_SCREEN_FADING_OUT" | "IS_PLAYER_SWITCH_IN_PROGRESS" => (0, None),
        "VI_GET_PLAYER_CHARACTER_HASH" => (1, None),
        "IS_EXPLOSION_IN_SPHERE" => (4, None),
        "GET_ENTITY_COORDS" => (3, Some(PED)),
        "GET_ENTITY_SPEED" | "IS_VEHICLE_SIREN_ON" | "IS_ENTITY_IN_AIR" | "GET_VEHICLE_ENGINE_HEALTH" => (2, Some(CAR)),
        "GET_ENTITY_HEIGHT_ABOVE_GROUND" => (3, Some(CAR)),
        "STAT_ID_GET_FLOAT" | "STAT_ID_GET_INT" => (2, None),
        "DISABLE_CONTROL_ACTION" => (3, None),
        "GET_ENTITY_MAX_HEALTH" | "GET_VEHICLE_PED_IS_USING" | "IS_SPECIAL_ABILITY_ACTIVE" => (3, Some(PED)),
        "IS_PED_IN_ANY_VEHICLE" => (5, Some(PED)),
        "_INVENTORY_GET_ITEM_QUANTITY_WITH_ITEMID" => (3, None),
        _ => (2, Some(PED)),
    };
    assert_eq!(args.len(), cells, "{name}");
    assert!(first.is_none_or(|h| args[..2] == h), "{name}: the handle goes in with both cells");
    let value = WORLD.lock().unwrap().iter().find(|w| w.0 == name).map_or(0, |w| w.1);
    match name.as_str() {
        "PLAYER_PED_ID" => c.returns[..2].copy_from_slice(&PED),
        "GET_VEHICLE_PED_IS_USING" => c.returns[..2].copy_from_slice(&CAR),
        // Rubbish above the 32 bits, as a real cell may hold
        _ => c.returns[0] = 0xDEAD_0000_0000_0000 | value,
    }
    OK
}
extern "C" fn resolve(_: *mut c_void, name: Str, out: *mut u64) -> i32 {
    let n = text(name).rsplit("::").next().unwrap().to_string();
    let mut names = NAMES.lock().unwrap();
    let at = names.iter().position(|x| *x == n).unwrap_or_else(|| {
        names.push(n);
        names.len() - 1
    });
    unsafe { *out = at as u64 + 1 };
    OK
}

fn table(id: usize) -> Host {
    Host {
        size: size_of::<Host>() as u32, abi_major: 1, abi_minor: 8, ctx: id as *mut c_void, log,
        register_tick: register, unregister_tick: unregister, query_capability: capability,
        register_ui: std::ptr::null(), unregister_ui: std::ptr::null(), invoke_native: invoke,
        invoke_interface: std::ptr::null(), resolve_native_name: resolve,
    }
}

fn play(title: &str, seconds: f64, changes: &[(&'static str, u64)]) {
    println!("--- {title}, {seconds} s");
    let quiet = [("GET_ENTITY_HEALTH", 200), ("GET_ENTITY_MAX_HEALTH", 200), ("GET_CLOCK_HOURS", 12),
        ("_INVENTORY_GET_INVENTORY_ID_FROM_PED", 9), ("_INVENTORY_GET_ITEM_QUANTITY_WITH_ITEMID", 3_128)];
    *WORLD.lock().unwrap() = changes.iter().copied().chain(quiet).collect();
    let (start, mut slowest) = (Instant::now(), Duration::ZERO);
    while start.elapsed().as_secs_f64() < seconds {
        for (_, f) in TICKERS.lock().unwrap().clone() {
            let t = Instant::now();
            f(std::ptr::null_mut(), 1.0 / 60.0);
            slowest = slowest.max(t.elapsed());
        }
        let mut message = MSG::default();
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe { DispatchMessageW(&message) };
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    println!("    slowest tick {slowest:?}");
}

type Init = unsafe extern "C" fn(*const Host, *mut Info) -> i32;
type Down = unsafe extern "C" fn(*const Host);
fn load(path: &Path, host: &Host) -> (win::Library, Down) {
    let lib = win::Library::load(path).expect("the plugin loads");
    let get = |n: &CStr| unsafe { lib.get::<*const c_void>(n) }.expect("export");
    let init: Init = unsafe { std::mem::transmute(get(c"vise_plugin_init")) };
    let mut info: Info = unsafe { std::mem::zeroed() };
    assert_eq!(unsafe { init(host, &mut info) }, OK);
    println!("{} {} by {}", text(info.name), text(info.version), text(info.author));
    (lib, unsafe { std::mem::transmute(get(c"vise_plugin_shutdown")) })
}

/// As a loader does it: the shutdown, then the code is gone from memory at once.
fn unload((lib, down): (win::Library, Down), host: &Host) {
    let t = Instant::now();
    unsafe { down(host) };
    unsafe { lib.free() };
    println!("    unloaded in {:?}", t.elapsed());
}

/// A window, for Windows: it can be seen, but lies beside every screen and never comes in front.
fn window(kind: PCWSTR, width: i32) -> HWND {
    unsafe { CreateWindowExW(WS_EX_NOACTIVATE, kind, w!("stand-in"), WS_POPUP | WS_VISIBLE, -30000, -30000, width, 360, None, None, None, None) }.unwrap()
}

/// Seconds since 1970, to lay beside what others note.
fn clock() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64()
}

fn ends(plugin: &Path, left: u64) {
    let host = table(1);
    let start = window(w!("STATIC"), 1280);
    let _plugin = load(plugin, &host);
    let stars = [("GET_PLAYER_WANTED_LEVEL", 3)];
    play("three stars, with the loader's window", 2.0, &stars);
    let mut game = window(w!("EDIT"), 640);
    unsafe { DestroyWindow(start) }.unwrap();
    play("with the game's", 2.0, &stars);
    for (title, how) in [("hidden", SW_HIDE), ("minimised", SW_SHOWMINNOACTIVE), ("shown", SW_SHOWNOACTIVATE)] {
        let _ = unsafe { ShowWindow(game, how) };
        play(title, 1.0, &stars);
    }
    unsafe { DestroyWindow(game) }.unwrap();
    play("without a window", 1.0, &stars);
    game = window(w!("EDIT"), 640);
    play("made anew", 1.0, &stars);
    println!("closed at {:.3}", clock());
    unsafe { DestroyWindow(game) }.unwrap();
    std::thread::sleep(Duration::from_millis(left));
    println!("gone at {:.3}", clock());
    let _ = unsafe { TerminateProcess(GetCurrentProcess(), 0) };
}

fn main() {
    let folder = std::env::args().nth(1).expect("folder with ViceLights.asi");
    let first = Path::new(&folder).join("ViceLights.asi");
    match std::env::args().nth(2).as_deref() {
        Some("--end") => return ends(&first, std::env::args().nth(3).and_then(|ms| ms.parse().ok()).expect("milliseconds")),
        Some("--page") => {
            let host = table(1);
            let plugin = load(&first, &host);
            let input = std::thread::spawn(|| std::io::stdin().lines().count());
            while !input.is_finished() {
                play("two stars", 2.0, &[("GET_PLAYER_WANTED_LEVEL", 2)]);
            }
            return unload(plugin, &host);
        }
        _ => {}
    }
    // ViceHook loads a copy, so the second one is a copy as well
    let second = Path::new(&folder).join("copy.asi");
    std::fs::copy(&first, &second).unwrap();
    let (a, b) = (table(1), table(2));
    let one = load(&first, &a);
    std::thread::sleep(Duration::from_millis(200));
    let two = load(&second, &b);
    const STARS: &str = "GET_PLAYER_WANTED_LEVEL";
    const HEALTH: &str = "GET_ENTITY_HEALTH";
    play("driving 90 km/h in the rain", 3.0, &[("IS_PED_IN_ANY_VEHICLE", 1), ("GET_ENTITY_SPEED", 25f32.to_bits().into()),
        ("_GET_PLAYER_RADIO_STATION_HASH", 0xFEDC_BA98), ("GET_RAIN_LEVEL", 0.5f32.to_bits().into())]);
    play("one star", 2.0, &[(STARS, 1)]);
    play("five stars and hurt", 3.0, &[(STARS, 5), (HEALTH, 40)]);
    play("cops lost", 2.0, &[(HEALTH, 40)]);
    play("dead", 1.0, &[(HEALTH, 0)]);
    println!("--- the first is unloaded, the second takes over");
    unload(one, &a);
    play("two stars", 3.0, &[(STARS, 2)]);
    unload(two, &b);
    println!("--- reloaded five times, at different moments of connecting");
    for wait in [0, 60, 300, 700, 1500] {
        let again = load(&second, &b);
        std::thread::sleep(Duration::from_millis(wait));
        unload(again, &b);
    }
    std::thread::sleep(Duration::from_secs(2));
    println!("alive");
}
