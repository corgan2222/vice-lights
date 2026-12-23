//! The loop that follows the game and feeds the PC's lights and the room.
//!
//! Only one copy drives the lights at a time, whoever holds `LIGHTS`: with VISE and ViceHook both there, two
//! plugins run in one game, and the settings program can be open too. While the game runs (`GAME`), the
//! settings program steps back and shows what the plugin reports.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use vice_lights_core::effects::{FPS, Grid, Leds, Looks, Rgba};
use vice_lights_core::game::Game;
use vice_lights_core::picture;
use vice_lights_core::show::Show;
use vice_lights_core::sound::Levels;
use vice_lights_core::tour::{self, Scene};

use crate::audio::Listener;
use crate::board::Board;
use crate::config::{self, Store};
use crate::ha::Account;
use crate::room::{self, HOLD_SECONDS, Room};
use crate::rig::{self, Backend, Choice, Rig};
use crate::screen::Watcher;
use crate::usb::{self, Found};
use crate::win::Claim;
use crate::{icue, lock, openrgb, tools};

const FRAME: Duration = Duration::from_millis(1000 / FPS as u64);
const TRIAL_SECONDS: f64 = 60.0;
/// The longest iCUE and OpenRGB take to answer after they were started.
const STARTING: Duration = Duration::from_secs(60);

/// The names two copies meet under. Tests use their own.
pub struct Names {
    pub lights: String,
    pub game: String,
}

impl Default for Names {
    fn default() -> Self {
        // A settings folder of its own is a copy of its own, for tests beside the real one.
        let own = std::env::var_os("VICE_LIGHTS_HOME").map(|p| "-".to_string() + &p.to_string_lossy().replace(['\\', '/', ':'], "_")).unwrap_or_default();
        Self { lights: format!("Local\\ViceLights-lights{own}"), game: format!("Local\\ViceLights-game{own}") }
    }
}

pub struct Options {
    /// What the game says now; None while there is none. The settings program always answers None.
    pub game: Box<dyn Fn() -> Option<Game> + Send>,
    /// In the game, as opposed to the settings program.
    pub plugin: bool,
    /// Leave the PC's own lights alone, for tests.
    pub pc_lights: bool,
    pub names: Names,
}

pub enum Command {
    /// Play the tour, or stop it.
    Tour(bool),
    /// A minute of "sound" or "screen" with what this PC plays and shows; anything else stops it.
    Try(String),
    /// Play one effect over and over, by the name of its switch; "" stops it.
    Test(String),
    /// Show the test pattern on one device of the PC, by its id, with all others dark; "" stops it.
    Device(String),
    /// Every light of the PC off, and off again after each test of a device.
    Dark(bool),
    /// Look for the PC's lights again.
    Scan,
    /// Set one of the effects' settings, from the menu in the game.
    Set(&'static str, Value),
}

/// What is played without the game, or in it instead of what happens there.
enum Play {
    /// Since when.
    Tour(f64),
    /// What this PC plays ("sound") or shows ("screen"), and until when.
    Try(String, f64),
    /// One effect, its scenes, and since when.
    Test(String, Vec<Scene>, f64),
    /// One device of the PC, or none: all dark. And since when.
    Device(Option<String>, f64),
}

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    /// The lights are given back until this is false again, see `Engine::leave`.
    away: AtomicBool,
    /// Held by who has the lights, until they are given back.
    turn: Mutex<()>,
    /// This copy has the lights.
    driving: AtomicBool,
    /// Whether the settings program waits for the end of this game; None while there was no need to ask it.
    guarded: Mutex<Option<bool>>,
    commands: Mutex<Vec<Command>>,
    report: Mutex<Value>,
    notes: Mutex<Vec<String>>,
    /// For the player, on the screen.
    notice: Mutex<Option<String>>,
}

impl Shared {
    fn stopping(&self) -> bool {
        self.stop.load(Ordering::SeqCst) || self.away.load(Ordering::SeqCst)
    }
    fn note(&self, text: String) {
        let mut notes = lock(&self.notes);
        if notes.len() < 50 {
            notes.push(text);
        }
    }
    /// Sleeps in short steps, so an end never waits long.
    fn rest(&self, time: Duration) {
        let until = Instant::now() + time;
        while !self.stopping() && Instant::now() < until {
            thread::sleep(FRAME.min(until.saturating_duration_since(Instant::now())));
        }
    }
}

pub struct Engine {
    shared: Arc<Shared>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Engine {
    pub fn start(store: Arc<Store>, account: Arc<Account>, options: Options) -> Self {
        let shared = Arc::new(Shared::default());
        let s = shared.clone();
        let thread = thread::Builder::new().name("vice-lights".into()).spawn(move || work(&s, store, account, options)).ok();
        Self { shared, thread: Mutex::new(thread) }
    }

    /// Has every light given back and ends, without waiting for it.
    pub fn end(&self) {
        self.shared.stop.store(true, Ordering::SeqCst);
    }

    /// Gives every light back and waits until that is done.
    pub fn stop(&self) {
        self.end();
        let _ = lock(&self.thread).take().map(JoinHandle::join);
    }

    /// Gives every light back, waits until that is done, and takes none until `again`: for a game that seems to end.
    pub fn leave(&self) {
        self.shared.away.store(true, Ordering::SeqCst);
        drop(lock(&self.shared.turn));
        lock(&self.shared.commands).clear();
    }

    pub fn again(&self) {
        self.shared.away.store(false, Ordering::SeqCst);
    }

    pub fn tell(&self, command: Command) {
        lock(&self.shared.commands).push(command);
    }

    /// {"status": ..., "devices": ..., "tour": ...} for the settings page; null at the very start.
    pub fn report(&self) -> Value {
        lock(&self.shared.report).clone()
    }

    /// Whether this copy has the lights, and not another one in the same game.
    pub fn drives(&self) -> bool {
        self.shared.driving.load(Ordering::SeqCst)
    }

    /// Whether the settings program waits for the end of this game and puts everything back then. If not, who
    /// runs this in the game has to do it: `leave`, and `tools::reopen`.
    pub fn guarded(&self) -> bool {
        *lock(&self.shared.guarded) == Some(true)
    }

    /// For the log, as what the engine itself has to say.
    pub fn note(&self, text: String) {
        self.shared.note(text);
    }

    /// The report, unless it is being written this moment. For the game's thread, which must never wait: a
    /// thread that holds a lock can be put aside by Windows for a whole time slice.
    pub fn try_report(&self) -> Option<Value> {
        self.shared.report.try_lock().ok().map(|report| report.clone())
    }

    /// Something to show the player for a moment, once. Never waits: what is not there now comes next time.
    pub fn notice(&self) -> Option<String> {
        self.shared.notice.try_lock().ok()?.take()
    }

    /// What happened since the last call, for a log. Never waits.
    pub fn notes(&self) -> Vec<String> {
        self.shared.notes.try_lock().map(|mut notes| std::mem::take(&mut *notes)).unwrap_or_default()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
    }
}

fn work(s: &Arc<Shared>, store: Arc<Store>, account: Arc<Account>, options: Options) {
    let clock = Instant::now();
    let _game = options.plugin.then(|| Claim::join(&options.names.game));
    let board = options.plugin.then(Board::create).flatten();
    let mut told = false;
    while !s.stop.load(Ordering::SeqCst) {
        if s.stopping() {
            thread::sleep(FRAME);
            continue;
        }
        let busy = !options.plugin && Claim::held(&options.names.game);
        match (!busy).then(|| Claim::take(&options.names.lights)).flatten() {
            Some(_claim) => {
                let _turn = lock(&s.turn);
                if s.stopping() {
                    continue;
                }
                s.driving.store(true, Ordering::SeqCst);
                Driver::new(s.clone(), store.clone(), account.clone(), clock).run(&options, board.as_ref());
                s.driving.store(false, Ordering::SeqCst);
            }
            None => {
                if options.plugin && !std::mem::replace(&mut told, true) {
                    s.note("another copy already drives the lights, this one only reads".into());
                }
                lock(&s.commands).clear();
                store.reload(); // the copy that has the lights may have changed something, and the page shows it
                if !options.plugin {
                    // the game has the lights: show what it does with them
                    let seen = Board::read().and_then(|t| serde_json::from_str(&t).ok()).filter(|_| busy);
                    *lock(&s.report) = seen.unwrap_or_else(|| json!({"status": idle(), "devices": {"controlled": [], "found": [], "problems": {}, "scanning": true}, "tour": false}));
                }
                s.rest(Duration::from_millis(if options.plugin { 1000 } else { 250 }));
            }
        }
    }
}

fn idle() -> Value {
    json!({"alive": false, "effect": "waiting", "title": "", "paused": false, "game": null, "looks": {}, "pc": [], "bands": null, "trial": null, "test": null, "picture": null, "grid": null, "device": null, "dark": false})
}

type Connected = (&'static str, Result<Box<dyn Backend>, String>);
enum Finding {
    Way(Connected),
    Usb(Vec<Found>),
    /// Programs that could not be closed.
    Tools(Vec<String>),
}

/// Connects to the PC's lights in the background: iCUE alone takes seconds when it is closed.
struct Scan {
    results: Receiver<Finding>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Scan {
    fn drop(&mut self) {
        let _ = self.thread.take().map(JoinHandle::join);
    }
}

struct Driver {
    s: Arc<Shared>,
    store: Arc<Store>,
    clock: Instant,
    show: Show,
    rig: Rig,
    usb: Vec<Found>,
    scan: Option<Scan>,
    devices: Value,
    shown: Vec<Rgba>,
    room: Room,
    /// How the room is reached, to notice a change.
    room_way: Value,
    account: Arc<Account>,
    listener: Listener,
    watcher: Watcher,
    play: Option<Play>,
    /// The user switched every light of the PC off.
    dark: bool,
    /// What the lights follow in the game, and what they may be turning to, since when.
    following: Option<&'static str>,
    turning: Option<(&'static str, Instant)>,
    /// Look once more when the search under way is done.
    again: bool,
    /// Other programs that drive lights, looked up now and then: the list of programs is long.
    tools: Option<(Instant, Value)>,
    tool_problems: Vec<String>,
    /// They are to be closed before the next search.
    sweep: bool,
    /// iCUE and OpenRGB, once they were started here (when, until they answer) or answered. Each is started
    /// once only: who closes it later wants it closed.
    launched: HashMap<&'static str, (Option<Instant>, Result<(), String>)>,
    alive_at: f64,
}

/// Has the settings program, where there is one, wait for the end of this game: a plugin ends with the game and
/// has little time to put the room's lights and closed programs back. Without it the plugin does that itself as
/// soon as the game's window closes, see its `keeper`.
fn guard(s: &Shared, store: &Store) {
    let mut guarded = lock(&s.guarded);
    if !Claim::held(&Names::default().game) || *guarded == Some(true) {
        return; // the settings program itself closes in good order and needs no guard
    }
    let exe = PathBuf::from(store.get()["exe"].as_str().unwrap_or_default());
    let started = exe.is_absolute() && crate::win::launch(&exe, &format!("--after {}", std::process::id()), exe.parent().unwrap_or(&exe)).is_ok();
    if guarded.replace(started).is_none() && !started {
        s.note("without ViceLights.exe: the plugin puts lights and programs back itself when the game's window closes".into());
    }
}

/// The settings of the PC's devices, without what is only noted there.
fn wanted(data: &Value) -> Value {
    let mut devices = data["devices"].clone();
    devices["counts"] = Value::Null;
    devices["tools"] = data["tools"].as_object().into_iter().flatten().filter(|(_, c)| *c == "close").map(|(id, _)| id.as_str()).collect();
    devices["openrgb_exe"] = data["openrgb_exe"].clone();
    devices
}

/// Closes the programs the user lets us close. What to tell about those that stay.
fn close_tools(s: &Shared, store: &Store, devices: &Value) -> Vec<String> {
    let data = store.get();
    let list = tools::to_close(devices, &data["tools"]);
    // Closed by the settings program just before the game, or in a game that crashed: they come back after this one
    if !list.is_empty() || !tools::closed(&store.folder).is_empty() {
        guard(s, store);
    }
    if list.is_empty() {
        return vec![];
    }
    let done: Vec<_> = list.into_iter().map(|t| tools::close(t, &store.folder).map(|()| s.note(format!("{} was closed", t.name)))).collect();
    if done.iter().any(Result::is_ok) {
        openrgb::rescan(devices["openrgb_host"].as_str().unwrap_or_default(), devices["openrgb_port"].as_u64().unwrap_or(6742) as u16);
    }
    done.into_iter().filter_map(Result::err).collect()
}

/// What decides how the room is reached.
fn way(data: &Value) -> Value {
    json!([room::source(data), data["hue"]["ip"], data["hue"]["key"]])
}

fn open_room(s: &Arc<Shared>, store: &Arc<Store>, account: &Arc<Account>) -> Room {
    let (s, store2) = (s.clone(), store.clone());
    let taken: Box<dyn FnOnce() + Send> = Box::new(move || guard(&s, &store2));
    Room::start(room::chosen(store, account), store.clone(), taken)
}

impl Driver {
    fn new(s: Arc<Shared>, store: Arc<Store>, account: Arc<Account>, clock: Instant) -> Self {
        Self {
            room: open_room(&s, &store, &account),
            room_way: way(&store.get()),
            account,
            listener: Listener::start(clock),
            watcher: Watcher::start(),
            s, store, clock, show: Show::default(), rig: Rig::default(), usb: vec![], scan: None, devices: Value::Null, shown: vec![],
            play: None, dark: false, following: None, turning: None, again: false, tools: None, tool_problems: vec![], sweep: true, launched: HashMap::new(), alive_at: f64::NEG_INFINITY,
        }
    }

    fn tools(&mut self, data: &Value) -> Value {
        if self.tools.as_ref().is_none_or(|(at, _)| at.elapsed() > Duration::from_secs(3)) {
            self.tools = Some((Instant::now(), tools::report(&self.devices, &data["tools"], &self.store.folder)));
        }
        self.tools.as_ref().map_or(Value::Null, |t| t.1.clone())
    }

    /// iCUE or OpenRGB did not answer: starts it if it does not run. What to tell the user.
    fn wake(&mut self, name: &'static str, why: String) -> String {
        if !self.launched.contains_key(name) {
            let text = |key: &str| self.devices[key].as_str().unwrap_or_default();
            let port = self.devices["openrgb_port"].as_u64().unwrap_or(6742) as u16;
            let done = match name {
                "iCUE" => icue::start(),
                "OpenRGB" => openrgb::start(Path::new(text("openrgb_exe")), text("openrgb_host"), port),
                _ => Ok(false),
            };
            if done != Ok(false) {
                self.launched.insert(name, (Some(Instant::now()), done.map(|_| ())));
            }
        }
        match self.launched.get(name) {
            Some((_, Err(problem))) => problem.clone(),
            Some((Some(at), _)) if at.elapsed() < STARTING => format!("{name} is starting…"),
            _ => why,
        }
    }

    /// Something was started and is not there yet: it takes a while to find its devices.
    fn starting(&self) -> bool {
        self.launched.values().any(|(at, done)| done.is_ok() && at.is_some_and(|at| at.elapsed() < STARTING))
    }

    fn now(&self) -> f64 {
        self.clock.elapsed().as_secs_f64()
    }

    /// Connects every way that is switched on and not there yet.
    fn look_for_lights(&mut self, usb: bool) {
        if self.scan.is_some() {
            return;
        }
        let ways: Vec<_> = rig::WAYS.into_iter().filter(|(way, name)| self.devices[*way] == true && !self.rig.has(name)).collect();
        let sweep = std::mem::take(&mut self.sweep);
        if ways.is_empty() && !usb && !sweep {
            return;
        }
        let (send, results) = channel();
        let (s, devices, store) = (self.s.clone(), self.devices.clone(), self.store.clone());
        // What a way before it has already is left to that one. The controller has a way of its own.
        let mut choice = Choice::of(&devices);
        choice.taken = self.rig.describe().into_iter().filter(|d| d.on).map(|d| d.name).collect();
        if devices["dualsense"] == true {
            choice.taken.push("DualSense".into());
        }
        let thread = thread::spawn(move || {
            if sweep {
                let _ = send.send(Finding::Tools(close_tools(&s, &store, &devices)));
                // Without a choice of the user, or when it is gone, it is looked for, once per search. The engine
                // starts what is saved
                let text = |key: &str| devices[key].as_str().unwrap_or_default();
                let known = text("openrgb_exe") == openrgb::NOT_WANTED || Path::new(text("openrgb_exe")).is_file();
                if devices["openrgb"] == true && !known && openrgb::here(text("openrgb_host"))
                    && let Some(exe) = openrgb::find()
                {
                    s.note(format!("OpenRGB: found {}", exe.display()));
                    let _ = store.update(&json!({"openrgb_exe": exe}));
                }
            }
            for (way, name) in ways {
                let found = rig::connect(way, &devices, &choice, &|| s.stopping());
                if let Ok(backend) = &found {
                    choice.taken.extend(backend.describe().into_iter().filter(|d| d.on).map(|d| d.name));
                }
                let _ = send.send(Finding::Way((name, found)));
            }
            if usb {
                let _ = send.send(Finding::Usb(usb::devices()));
            }
        });
        self.scan = Some(Scan { results, thread: Some(thread) });
    }

    fn take_found_lights(&mut self) {
        loop {
            let Some(scan) = &self.scan else { return };
            match scan.results.try_recv() {
                Ok(Finding::Way((name, found))) => {
                    let found = found.map_err(|why| self.wake(name, why));
                    if found.is_ok() {
                        self.launched.insert(name, (None, Ok(())));
                    }
                    let new = match &found {
                        Ok(b) => Some(b.describe().iter().map(|d| format!("{} ({} lights{})", d.name, d.leds, if d.on { "" } else { ", off" })).collect::<Vec<_>>().join(", ")).filter(|t| !t.is_empty()),
                        Err(why) => Some(why.clone()).filter(|why| self.rig.problems.get(name).is_none_or(|old| old != why)),
                    };
                    if let Some(text) = new {
                        self.s.note(format!("{name}: {text}"));
                    }
                    if ["iCUE", "Chroma"].contains(&name) && found.is_ok() && self.rig.has("OpenRGB") {
                        self.rig.drop_way("OpenRGB"); // it was there first: some of its devices are the other's now
                        self.again = true;
                    }
                    self.rig.add(name, found);
                    self.shown.clear();
                }
                Ok(Finding::Usb(found)) => self.usb = found,
                Ok(Finding::Tools(problems)) => (self.tools, self.tool_problems) = (None, problems),
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(_) => break,
            }
        }
        self.scan = None;
        if std::mem::take(&mut self.again) {
            self.look_for_lights(false);
        }
    }

    /// Tells the player when the lights follow something else: the music, the screen or the game's world.
    /// Only what has lasted a moment, so that a pause in the music says nothing.
    fn announce(&mut self, following: Option<&'static str>, wanted: bool) {
        let Some(new) = following else {
            (self.following, self.turning) = (None, None);
            return;
        };
        match (self.following, self.turning) {
            (None, _) => self.following = Some(new), // the first one after the start is no change
            (Some(old), _) if old == new => self.turning = None,
            (_, Some((next, since))) if next == new => {
                if since.elapsed() > Duration::from_millis(1500) {
                    (self.following, self.turning) = (Some(new), None);
                    if wanted {
                        *lock(&self.s.notice) = Some(format!("Lights: {new}"));
                    }
                }
            }
            _ => self.turning = Some((new, Instant::now())),
        }
    }

    /// Plays something else, or nothing.
    fn change(&mut self, play: Option<Play>) {
        self.show = if matches!(play, Some(Play::Test(..))) { Show::trial() } else { Show::default() };
        self.play = play;
        self.dark = false; // whatever else is played ends it
        self.alive_at = f64::NEG_INFINITY; // nothing to hold on to: the room gets its light back at once
    }

    fn obey(&mut self, pc_lights: bool) {
        let commands = std::mem::take(&mut *lock(&self.s.commands));
        for command in commands {
            match command {
                Command::Scan if !pc_lights => {}
                Command::Scan => {
                    self.launched.clear();
                    self.sweep = true;
                    self.rig = Rig::default();
                    self.shown.clear();
                    self.look_for_lights(true);
                }
                Command::Set(name, value) => {
                    if let Err(why) = self.store.update(&config::change(&["effects", name], value)) {
                        self.s.note(why);
                    }
                }
                Command::Test(name) => {
                    let scenes = tour::trial(&name);
                    let known = !scenes.is_empty() || name == "ambilight" || name.strip_prefix("ambilight:").is_some_and(|p| picture::picture(p, 0.0).is_some());
                    self.change(known.then(|| Play::Test(name, scenes, self.now())));
                }
                Command::Tour(on) => self.change(on.then(|| Play::Tour(self.now()))),
                Command::Try(kind) => self.change(["sound", "screen"].contains(&kind.as_str()).then(|| Play::Try(kind, self.now() + TRIAL_SECONDS))),
                Command::Device(id) => {
                    let dark = self.dark;
                    let one = Some(id).filter(|id| !id.is_empty());
                    self.change((one.is_some() || dark).then(|| Play::Device(one, self.now())));
                    self.dark = dark;
                }
                Command::Dark(on) => {
                    self.change(on.then(|| Play::Device(None, self.now())));
                    self.dark = on;
                }
            }
        }
    }

    fn run(&mut self, options: &Options, board: Option<&Board>) {
        let [mut checked, mut plugged, mut retried, mut told, mut listened] = [Instant::now(); 5];
        self.devices = wanted(&self.store.get());
        if options.pc_lights {
            self.look_for_lights(!options.plugin);
        }
        while !self.s.stopping() {
            if checked.elapsed() > Duration::from_secs(1) {
                checked = Instant::now();
                self.store.reload();
                if !options.plugin && Claim::held(&options.names.game) {
                    return; // the game was started: the lights are its own now
                }
            }
            let data = self.store.get();
            if wanted(&data) != self.devices {
                let new = wanted(&data);
                if ["icue", "openrgb", "openrgb_exe"].iter().any(|k| new[k] != self.devices[k]) {
                    self.launched.clear();
                }
                self.sweep |= ["tools", "icue", "chroma", "openrgb"].iter().any(|k| new[k] != self.devices[k]);
                self.devices = new;
                self.tools = None;
                if options.pc_lights {
                    self.rig = Rig::default();
                    self.shown.clear();
                    self.scan = None;
                    self.look_for_lights(false);
                }
            }
            if way(&data) != self.room_way {
                self.room_way = way(&data);
                self.room.close(); // the lights of the old way go back first
                self.room = open_room(&self.s, &self.store, &self.account);
            }
            self.obey(options.pc_lights);
            self.take_found_lights();
            if options.pc_lights {
                if plugged.elapsed() > Duration::from_secs(5) {
                    plugged = Instant::now(); // a controller may have been plugged in, or switched off
                    if self.rig.refresh() {
                        self.shown.clear();
                    }
                }
                if retried.elapsed() > Duration::from_secs(if self.starting() { 3 } else { 10 }) {
                    retried = Instant::now(); // iCUE or OpenRGB may have been started later than the game
                    self.look_for_lights(false);
                }
                if listened.elapsed() > Duration::from_millis(500) {
                    listened = Instant::now();
                    if self.rig.drop_lost() {
                        self.shown.clear();
                        self.look_for_lights(false);
                    }
                }
            }
            let report = self.frame(&data, options);
            let alive = report["status"]["alive"] == true;
            if let Some(board) = board
                && told.elapsed() > Duration::from_millis(200)
            {
                told = Instant::now();
                board.write(&report.to_string());
            }
            *lock(&self.s.report) = report;
            self.s.rest(if alive { FRAME } else { FRAME * 4 });
        }
    }

    fn frame(&mut self, data: &Value, options: &Options) -> Value {
        let now = self.now();
        let mut fx = config::effects(data);
        match &self.play {
            Some(Play::Tour(from)) if tour::at(now - from).is_none() => self.change(None),
            Some(Play::Try(_, until)) if now > *until => self.change(None),
            _ => {}
        }
        let (mut music, mut title, mut trial, mut test, mut scenes) = (false, "", None, None, false);
        let mut drawn: Option<(String, (&str, Grid))> = None;
        let game = match &self.play {
            Some(Play::Tour(from)) => tour::at(now - from).map(|scene| {
                (music, title, scenes) = (scene.music, scene.title, true);
                fx.enabled = true;
                scene.game
            }),
            Some(Play::Test(name, list, from)) => {
                // "ambilight:orbit" plays a picture in place of the screen
                let (effect, wanted) = name.split_once(':').map_or((name.as_str(), None), |(effect, p)| (effect, Some(p)));
                test = Some(effect.to_string());
                tour::trial_settings(effect, &mut fx);
                drawn = wanted.and_then(|p| Some((p.to_string(), picture::picture(p, now - from)?)));
                scenes = effect != "ambilight" || drawn.is_some(); // that one alone shows the real screen
                Some(tour::again(list, now - from).map_or(Game::NOON, |scene| {
                    music = scene.music;
                    scene.game
                }))
            }
            Some(Play::Try(kind, _)) => {
                trial = Some(kind.clone());
                tour::trial_settings(if kind == "sound" { "sound" } else { "ambilight" }, &mut fx);
                // as if the radio played in a car at night
                Some(if kind == "sound" { Game { hour: 23, vehicle: true, radio: 305, ..Game::NOON } } else { Game::NOON })
            }
            Some(Play::Device(..)) => None,
            None => (options.game)(),
        };
        // One device by itself: the room and all others stay as they are
        let single = if let Some(Play::Device(id, from)) = &self.play { Some((id.clone(), now - from)) } else { None };
        let alive = game.is_some();
        if alive {
            self.alive_at = now;
        }
        let levels = if music { Levels::synthetic(now) } else { self.listener.levels() };
        let grid = drawn.as_ref().map(|d| d.1.1.clone()).or_else(|| if scenes { None } else { self.watcher.grid() });
        let mut frame = self.show.frame(now, game.as_ref(), &fx, &self.rig.leds, Some(&levels), grid.as_ref());
        // The sound is only listened to, and the screen only read, while it can matter.
        self.listener.want(frame.listen && !scenes, fx.calm);
        self.watcher.want(frame.watch && !scenes, data["effects"]["ambilight_screen"].as_u64().unwrap_or(0) as usize);
        let paused = game.is_some_and(|g| g.paused);
        if frame.looks.is_some() || !fx.enabled || paused || now - self.alive_at > HOLD_SECONDS {
            self.room.want(frame.looks.filter(|_| fx.room)); // None: switched off, or the game is closed
        }
        if let Some((id, since)) = &single {
            let device = id.as_ref().and_then(|id| self.rig.number(id));
            frame.colors = self.rig.leds.check(device, *since);
        }
        if frame.colors != self.shown {
            if self.rig.show(&frame.colors) {
                self.shown = frame.colors;
            } else {
                self.s.note("a device was lost, looking again".into());
                self.shown.clear();
                self.look_for_lights(false);
            }
        }
        let dancing = frame.name == "music" || (frame.listen && vice_lights_core::effects::sound_on(&game.unwrap_or(Game::NONE), &fx, &levels, now));
        if options.plugin {
            let following = (alive && fx.enabled && !paused && self.play.is_none()).then(|| if dancing { "Equalizer" } else if frame.watch && grid.is_some() { "Ambilight" } else { "Game world" });
            self.announce(following, data["effects"]["announce"] != false);
        }
        let looks = frame.looks.unwrap_or(Looks::default());
        let looks: serde_json::Map<String, Value> = [("sky", looks.sky), ("left", looks.left), ("right", looks.right), ("floor", looks.floor)]
            .into_iter()
            .filter_map(|(name, l)| l.map(|l| (name.into(), json!([l.color[0], l.color[1], l.color[2], l.level.round()]))))
            .collect();
        let mut devices = self.rig.report(&self.usb);
        devices["scanning"] = self.scan.is_some().into();
        devices["tools"] = self.tools(data);
        devices["tool_problems"] = self.tool_problems.clone().into();
        json!({
            "tour": matches!(self.play, Some(Play::Tour(_))),
            "devices": devices,
            "status": {
                "alive": alive || single.is_some(), "device": single.as_ref().and_then(|s| s.0.as_ref()), "dark": self.dark, "effect": frame.name, "title": title, "paused": paused, "room": self.room.status(),
                "sound": self.listener.problem(), "screen": self.watcher.problem(), "trial": trial,
                // while the ambilight is tried out: which picture was asked for, which one shows, and what is seen
                "picture": drawn.as_ref().map(|d| json!([d.0, d.1.0])),
                "grid": if test.as_deref() == Some("ambilight") { json!(grid) } else { Value::Null },
                "test": test,
                // what the lights show right now, for the pictures on the settings page
                "looks": looks,
                "pc": if single.is_some() || frame.listen || alive && fx.enabled && !paused { self.rig.swatches(&self.shown) } else { json!([]) },
                "pc_halves": if alive || single.is_some() { self.rig.leds.halves(&self.shown) } else { [None; 2] },
                "bands": dancing.then(|| levels.bands.map(|b| (b * 100.0).round() / 100.0)),
            },
        })
    }
}

/// The lights of the PC and of the room go back at the same time: a game that ends leaves little of it. The end of
/// `room` waits for its own. `Leds` of a rig that is gone are none.
impl Drop for Driver {
    fn drop(&mut self) {
        self.room.end();
        self.rig.clear();
        self.scan = None; // waits for its thread, which may be in the middle of connecting
        self.rig.leds = Leds::default();
    }
}
