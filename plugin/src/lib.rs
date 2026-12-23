//! Vice Lights inside the game: reads what happens and drives the lights. One file for both VISE and ViceHook.
//!
//! The game thread only reads a few values and one key. Everything slow happens on threads of the engine.
#![allow(non_snake_case)] // the file is called ViceLights.asi
mod bench;
mod hold;
mod hud;
mod keeper;
mod key;
mod menu;
mod mouse;
mod read;
mod stats;
mod vicehook;
mod vise;

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use read::{Natives, Reader};
use vice_lights_core::game::Game;
use vice_lights_core::progress::Progress;
use vice_lights_engine::config::{self, Store};
use vice_lights_engine::ha::Account;
use vice_lights_engine::run::{Command, Engine, Names, Options};
use vice_lights_engine::share::{Share, allowed};
use vice_lights_engine::{lock, win};
use vise::{Handle, Host, Info};

/// A part of the game's values is read this often: see `read::Reader`.
const SAMPLE_SECONDS: f64 = 0.05;
/// No values for this long means the game loads: the lights go back.
const STALE: Duration = Duration::from_secs(4);
/// The game's pause menu stops every mod's ticks: none for this long means it is open.
const PAUSED: Duration = Duration::from_millis(1500);

static GAME: Mutex<Option<(Game, Instant)>> = Mutex::new(None);
/// The player's progress as last read; empty before that, and unless it is wanted.
static PROGRESS: Mutex<Progress> = Mutex::new(vec![]);
static TICKED: Mutex<Option<Instant>> = Mutex::new(None);
static PLUGIN: Mutex<Option<Plugin>> = Mutex::new(None);

struct Plugin {
    host: Host,
    tick: Handle,
    engine: Arc<Engine>,
    keeper: keeper::Keeper,
    share: Share,
    store: Arc<Store>,
    since: f64,
    reader: Option<Reader>,
    stats: Option<stats::Stats>,
    /// Counts the samples: what is not urgent is done every other one.
    samples: u32,
    seen: bool,
    /// The new values as last told in the log: what they are in the game is not known for sure yet.
    told: (i64, i64, i64, bool, bool, bool, i64, bool, bool),
    keys: key::Keys,
    mouse: mouse::Mouse,
    hud: Option<hud::Hud>,
    menu: menu::Menu,
    /// ViceHook's keys and controller, once its library is there.
    hook: Option<vicehook::ViceHook>,
    /// The settings as last read: the game's thread does not wait for them.
    data: Arc<serde_json::Value>,
    /// When a slow tick was last told.
    slow: Option<Instant>,
    /// Measures the calls into the game while the menu's Debug page is open.
    bench: Option<bench::Bench>,
    /// The effect and the shots last told to the log, and when.
    said: ((String, i64), Option<Instant>),
    /// The key of the menu was said once.
    greeted: bool,
    /// Nothing was ever set up: the greeting says where that is done.
    new: bool,
    /// The game's function that switches one of its actions off for a frame; looked up once.
    disable: Option<Option<u64>>,
}

impl Plugin {
    /// To the player, on the screen: in ViceHook's corner, beside what other mods say, or in our own.
    fn tell(&self, text: String) {
        if !self.hook.as_ref().is_some_and(|hook| hook.notify(&text)) {
            hud::show(text);
        }
    }

    fn step(&mut self, dt: f64) {
        let began = Instant::now();
        self.keeper.tick();
        if let Some(new) = self.store.try_get() {
            self.data = new;
        }
        let data = self.data.clone();
        let t_settings = began.elapsed();
        let menu = self.keys.take();
        let moves = self.mouse.take(self.menu.holds_input());
        let t_hotkeys = began.elapsed();
        // The Debug page: every call into the game once in this tick, with its time
        if std::mem::take(&mut self.menu.measure)
            && let Some(bench) = &mut self.bench
        {
            bench.start();
        }
        let measuring = self.menu.debugging() || self.bench.as_ref().is_some_and(bench::Bench::running);
        let measured = measuring.then(|| {
            let host = self.host;
            let bench = self.bench.get_or_insert_with(|| bench::Bench::new(&host));
            let runner = win::program_file();
            bench.step(&host, self.hook.as_ref(), dt, &self.store.folder, runner.parent().unwrap_or(&runner));
            bench.shown()
        });
        let t_bench = began.elapsed();
        // Only the copy that drives the lights has the menu: two loaders may each have loaded one
        for (key, value) in self.menu.step(&data, menu, moves, self.hud.is_some() && self.engine.drives(), self.hook.as_ref(), measured) {
            self.engine.tell(Command::Set(key, value));
        }
        if std::mem::take(&mut self.menu.test_changed) {
            self.engine.tell(Command::Test(self.menu.testing.unwrap_or_default().into()));
            self.keeper.menu_plays();
        }
        if std::mem::take(&mut self.menu.open_settings) {
            self.keeper.open();
        }
        let t_menu = began.elapsed();
        // While the menu is open, and a moment longer, the game does not act on the buttons that work it
        if self.menu.holds_input() {
            let host = self.host;
            if let Some(disable) = *self.disable.get_or_insert_with(|| host.has("natives").then(|| host.native("PAD::DISABLE_CONTROL_ACTION")).flatten()) {
                hold::actions(&host, disable);
            }
        }
        let keys = began.elapsed();
        let slowest_key = self.menu.slowest;
        let parts = [("settings", t_settings), ("the key", t_hotkeys - t_settings), ("measuring", t_bench - t_hotkeys), ("the menu", t_menu - t_bench), ("holding the game", keys - t_menu)];
        let longest = parts.into_iter().max_by_key(|p| p.1).unwrap_or(("nothing", Duration::ZERO));
        if let Some(reader) = &mut self.reader {
            for event in self.hook.as_ref().map(vicehook::ViceHook::events).unwrap_or_default() {
                self.host.say(vise::INFO, &format!("Vice Lights: ViceHook tells {event:?}"));
                reader.hear(event);
            }
            reader.watch(&self.host);
        }
        self.since += dt;
        if self.since < SAMPLE_SECONDS {
            return;
        }
        self.since = 0.0;
        self.samples = self.samples.wrapping_add(1);
        if self.samples % 2 == 0 {
            if self.hook.is_none() && self.samples % 20 == 0 {
                self.hook = vicehook::ViceHook::find(); // it may be loaded after this plugin
                if let (Some(hook), Some(reader)) = (&self.hook, &mut self.reader) {
                    reader.listen(hook.tells());
                }
                if let Some(hook) = &self.hook {
                    self.host.say(vise::INFO, &format!("Vice Lights: the menu takes its input from {}", hook.about()));
                }
            }
            if let Some(address) = self.keeper.address() {
                self.menu.address = address;
            }
            // By ViceHook where it is loaded, as other mods do it: it may come a moment later
            if !self.greeted && self.hud.is_some() && self.engine.drives() && (self.hook.is_some() || self.samples > 200) {
                self.greeted = true;
                if let Some(text) = if self.new { menu::first_greeting(&data, &self.menu.address) } else { menu::greeting(&data) } {
                    self.tell(text);
                }
            }
            if let Some(report) = self.engine.try_report() {
                self.menu.now = report["status"]["effect"].as_str().unwrap_or_default().into();
                self.menu.playstation = report["devices"]["controlled"].to_string().contains("DualSense") || self.hook.as_ref().is_some_and(vicehook::ViceHook::playstation);
            }
            for text in std::mem::take(&mut self.menu.notes) {
                self.host.say(vise::INFO, &format!("Vice Lights: {text}"));
            }
            for text in self.engine.notes() {
                self.host.say(vise::INFO, &format!("Vice Lights: {text}"));
            }
            if let Some(text) = self.engine.notice() {
                self.host.say(vise::INFO, &format!("Vice Lights: {text}"));
                self.tell(menu::said(&text, &data));
            }
        }
        let told = began.elapsed();
        let host = self.host;
        if self.reader.is_none() {
            if !host.has("natives") {
                return;
            }
            let (natives, missing) = Natives::find(&host);
            if !missing.is_empty() {
                host.say(vise::WARN, &format!("Vice Lights: this loader does not know {}", missing.join(", ")));
            }
            let mut reader = Reader::new(natives);
            reader.listen(self.hook.as_ref().is_some_and(vicehook::ViceHook::tells));
            self.reader = Some(reader);
        }
        let Some(reader) = self.reader.as_mut() else { return };
        let game = reader.step(&host);
        let (read, slowest) = (reader.last, reader.slowest);
        // The progress, only for who wants it in Home Assistant. Not while a saved game is loaded
        let before = began.elapsed();
        if !allowed(&data) {
            if self.stats.is_some()
                && let Ok(mut now) = PROGRESS.try_lock()
            {
                now.clear();
                self.stats = None;
            }
        } else {
            let stats = self.stats.get_or_insert_with(|| stats::Stats::new(&host));
            if game.is_none_or(|g| g.black || g.switching) {
                stats.forget();
            } else if let Ok(mut now) = PROGRESS.try_lock()
                && let Some(new) = stats.step(&host)
            {
                if stats.rounds == 1 || now.is_empty() != new.is_empty() {
                    host.say(vise::INFO, &format!("Vice Lights: the progress as read, empty if a line was missing: {new:?}"));
                }
                *now = new;
            }
        }
        let progress = began.elapsed() - before;
        let Some(game) = game else { return };
        if !std::mem::replace(&mut self.seen, true) {
            host.say(vise::INFO, &format!("Vice Lights: first values {game:?}"));
        }
        let new = (game.wind / 3, game.snow, game.character, game.blast, game.black, game.switching, game.engine / 10, game.air, game.chute);
        if new != std::mem::replace(&mut self.told, new) {
            host.say(vise::INFO, &format!("Vice Lights: wind {}, snow {}, character {:#x}, explosion {}, black {}, switching {}, engine {} %, in the air {}, {} m up, parachute {}, shots {}", game.wind, new.1, new.2, new.3, new.4, new.5, game.engine, new.7, game.height, new.8, game.shots));
        }
        // What the lights show and the shots, once a second at most
        let said = (self.menu.now.clone(), game.shots);
        if said != self.said.0 && self.said.1.is_none_or(|at| at.elapsed() > Duration::from_secs(1)) {
            host.say(vise::INFO, &format!("Vice Lights: shows {}, {} shots so far", said.0, said.1));
            self.said = (said, Some(Instant::now()));
        }
        if let Ok(mut now) = GAME.try_lock() {
            *now = Some((game, Instant::now()));
        }
        // The game must not stutter because of the lights: say where the time went, now and then
        let all = began.elapsed();
        if all > Duration::from_millis(6) && !measuring && self.slow.is_none_or(|at| at.elapsed() > Duration::from_secs(20)) {
            self.slow = Some(Instant::now());
            host.say(vise::WARN, &format!("Vice Lights: a slow tick of {all:?}: keys and menu {keys:?} (mostly {} {:?}; in the menu {} {:?}), notes {:?}, the game's values ({:?}) {:?}, of that {} {:?}, the progress {progress:?}", longest.0, longest.1, slowest_key.0, slowest_key.1, told - keys, read.0, read.1, slowest.0, slowest.1));
        }
    }
}

extern "C" fn on_tick(_: *mut c_void, dt: f64) {
    let _ = catch_unwind(|| {
        vice_lights_engine::machine::FRAMES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        // Never wait on the game thread: a missed tick does not matter.
        if let Ok(mut at) = TICKED.try_lock() {
            *at = Some(Instant::now());
        }
        if let Ok(mut p) = PLUGIN.try_lock()
            && let Some(p) = p.as_mut()
        {
            p.step(dt);
        }
    });
}

/// The values as last read. Without ticks the game is paused, and they stand still; with ticks but without new
/// values it loads.
fn current(values: Option<(Game, Instant)>, ticked: Option<Instant>, now: Instant) -> Option<Game> {
    let (game, at) = values?;
    let paused = ticked.is_some_and(|ticked| now.saturating_duration_since(ticked) > PAUSED);
    let until = if paused { ticked.unwrap_or(now) } else { now };
    (until.saturating_duration_since(at) < STALE).then_some(Game { paused, ..game })
}

/// This copy's .ini. ViceHook may load the plugin from a copy elsewhere: then those in the runner's folders.
fn inis() -> Vec<PathBuf> {
    let beside = win::this_file().with_file_name("ViceLights.ini");
    if beside.is_file() {
        return vec![beside];
    }
    let runner = win::program_file();
    ["plugins", "mods"].iter().map(|d| runner.with_file_name(d).join("ViceLights.ini")).filter(|p| p.is_file()).collect()
}

fn start(host: Host, hud: Option<hud::Hud>, slot: &mut Option<Plugin>) -> i32 {
    *lock(&GAME) = None;
    *lock(&TICKED) = None;
    lock(&PROGRESS).clear();
    let mut tick = Handle::default();
    let status = (host.register_tick)(host.ctx, on_tick, std::ptr::null_mut(), &mut tick);
    if status != vise::OK {
        return status;
    }
    host.say(vise::INFO, &format!("Vice Lights: loaded, ABI 1.{}, from {}", host.abi_minor, win::this_file().display()));
    if hud.is_none() {
        host.say(vise::WARN, "Vice Lights: this loader cannot draw on the screen, so the menu in the game and the notices are not shown");
    }
    let new = !config::home().join("config.json").is_file();
    let store = Arc::new(Store::open(config::home(), inis()));
    let account = Arc::new(Account::new(store.clone()));
    let game = || current(*lock(&GAME), *lock(&TICKED), Instant::now());
    // Beside a real game nothing but a test sets this, see examples/host.rs
    let pc_lights = std::env::var_os("VICE_LIGHTS_NO_PC_LIGHTS").is_none();
    let engine = Arc::new(Engine::start(store.clone(), account.clone(), Options { game: Box::new(game), plugin: true, pc_lights, names: Names::default() }));
    let keeper = keeper::Keeper::start(store.clone(), account.clone(), engine.clone());
    // Only the copy that drives the lights tells Home Assistant what happens
    let (e1, e2) = (engine.clone(), engine.clone());
    let now = move || e1.drives().then(|| (current(*lock(&GAME), *lock(&TICKED), Instant::now()), lock(&PROGRESS).clone()));
    let share = Share::start(store.clone(), account, Box::new(now), Box::new(move |text| e2.note(text)));
    let data = store.get();
    let keys = key::Keys::watch(store.clone());
    *slot = Some(Plugin { host, tick, engine, keeper, share, new, store, since: 0.0, reader: None, stats: None, samples: 0, seen: false, told: Default::default(), said: Default::default(), keys, mouse: mouse::Mouse::watch(), hud, menu: menu::Menu::default(), hook: None, data, slow: None, bench: None, greeted: false, disable: None });
    vise::OK
}

/// # Safety
/// Called by the loader with its own table, which stays valid until the shutdown returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vise_plugin_init(host: *const Host, info: *mut Info) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if host.is_null() || info.is_null() {
            return vise::ERR_INVALID_ARG;
        }
        // The first two fields are there in every version; the rest only after this check.
        let (size, major) = unsafe { ((&raw const (*host).size).read(), (&raw const (*host).abi_major).read()) };
        if major != 1 || (size as usize) < size_of::<Host>() {
            return vise::ERR_ABI_MISMATCH;
        }
        unsafe {
            info.write(Info {
                size: size_of::<Info>() as u32,
                abi_major: 1,
                abi_minor: 1,
                name: "Vice Lights".into(),
                version: env!("CARGO_PKG_VERSION").into(),
                author: "corgan2222".into(),
            });
        }
        let mut slot = lock(&PLUGIN);
        if slot.is_some() { vise::ERR_INTERNAL } else { start(unsafe { *host }, unsafe { hud::Hud::of(host, size) }, &mut slot) }
    }))
    .unwrap_or(vise::ERR_INTERNAL)
}

/// # Safety
/// Called once by the loader before it unloads the plugin. No thread of ours may be left after it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vise_plugin_shutdown(_host: *const Host) {
    let _ = catch_unwind(|| {
        let Some(p) = lock(&PLUGIN).take() else { return };
        (p.host.unregister_tick)(p.host.ctx, p.tick);
        drop(p.hud);
        p.keeper.end(); // it ends the settings page
        p.engine.end(); // all at once, before waiting for every thread of each
        p.share.end();
        drop(p.keeper);
        drop(p.share);
        p.engine.stop();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layouts_match_the_header() {
        assert_eq!(size_of::<vise::NativeCall>(), 16 + 32 * 8 + 4 * 8);
        assert_eq!(size_of::<Host>(), 16 + 9 * 8);
        assert_eq!(size_of::<Info>(), 8 + 3 * 16);
        // Counted in vise.h: is_menu_open to script_wait lie between
        assert_eq!(std::mem::offset_of!(vise::Host4, register_hud), 16 + (9 + 8) * 8);
        assert_eq!(std::mem::offset_of!(vise::Draw, rect), 24);
        assert_eq!(std::mem::offset_of!(vise::Draw, text), 24 + 3 * 8);
    }

    #[test]
    fn without_ticks_the_game_is_paused_and_with_ticks_alone_it_loads() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let state = |read, ticked, now| current(Some((Game::NOON, at(read))), Some(at(ticked)), at(now)).map(|g| g.paused);
        assert_eq!(state(1000, 1000, 1500), Some(false));
        assert_eq!(state(1000, 1000, 2600), Some(true));
        assert_eq!(state(1000, 1000, 3_600_000), Some(true)); // however long
        assert_eq!(state(1000, 6000, 6000), None);
        assert_eq!(state(1000, 6000, 60_000), None); // paused, but nothing was known before
        assert_eq!(current(None, None, start), None);
    }
}
