//! The menu in the game, where every effect can be switched. Drawn on the loader's overlay in the look of
//! bwcon's HUD Meters: leaning panels, the pages on the left, their lines in the middle, and on the right
//! what the chosen line does.
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::Value;
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

use crate::bench;
use crate::key;
use crate::mouse::Moves;
use crate::vicehook::{self, ViceHook};
use crate::vise::Draw;

/// The size of the overlay as last drawn, in whole pixels: the mouse is told in parts of it.
static SCREEN: [std::sync::atomic::AtomicU32; 2] = [std::sync::atomic::AtomicU32::new(1280), std::sync::atomic::AtomicU32::new(720)];

/// What the overlay shows; None while the menu is closed. Written by the game thread, read by the one that draws.
pub static VIEW: Mutex<Option<View>> = Mutex::new(None);

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Switch,
    /// A brightness in percent, with its lowest value.
    Level(i64),
    Text,
    /// Enter does something.
    Action,
}

struct Line {
    key: &'static str,
    /// English and German.
    name: [&'static str; 2],
    about: [&'static str; 2],
    kind: Kind,
}

const fn switch(key: &'static str, name: [&'static str; 2], about: [&'static str; 2]) -> Line {
    Line { key, name, about, kind: Kind::Switch }
}
const fn level(key: &'static str, low: i64, name: [&'static str; 2], about: [&'static str; 2]) -> Line {
    Line { key, name, about, kind: Kind::Level(low) }
}
const fn action(key: &'static str, name: [&'static str; 2], about: [&'static str; 2]) -> Line {
    Line { key, name, about, kind: Kind::Action }
}
const fn text(key: &'static str, name: [&'static str; 2], about: [&'static str; 2]) -> Line {
    Line { key, name, about, kind: Kind::Text }
}

struct Page {
    name: [&'static str; 2],
    lines: &'static [Line],
}

static PAGES: [Page; 5] = [
    // what the lights follow, then the light itself
    Page { name: ["Mode + light", "Modus + Licht"], lines: &[
        switch("sound", ["Equalizer", "Equalizer"], ["Bass on the floor, the two sides on the lamps, treble on the ceiling. The PC shows bars.", "Bass am Boden, die beiden Seiten auf den Lampen, Höhen an der Decke. Der PC zeigt Balken."]),
        switch("sound_radio", ["With the radio", "Beim Radio"], ["The equalizer plays while the radio plays in a vehicle.", "Der Equalizer spielt, solange im Fahrzeug das Radio läuft."]),
        switch("sound_indoors", ["In clubs", "In Clubs"], ["The equalizer plays indoors, where music with a steady bass plays.", "Der Equalizer spielt drinnen, wo Musik mit durchgehendem Bass läuft."]),
        switch("ambilight", ["Ambilight", "Ambilight"], ["Each place shows the edge of the screen it is next to, the PC shows the whole picture.", "Jeder Ort zeigt den Bildschirmrand, der ihm am nächsten ist, der PC das ganze Bild."]),
        switch("enabled", ["Lights on", "Lichter an"], ["Everything Vice Lights does. Off: all lights are your own again.", "Alles, was Vice Lights macht. Aus: Alle Lichter gehören wieder dir."]),
        switch("room", ["Room lights", "Raumlicht"], ["The lamps of your room. Off: only the PC's lights take part.", "Die Lampen im Raum. Aus: Nur die PC-Lichter machen mit."]),
        switch("calm", ["No flashes", "Ohne Blitze"], ["Slow fades instead of flashes: no lightning, no hit flash, police lights fade slowly.", "Sanfte Übergänge statt Blitze: kein Gewitter, kein Trefferblitz, Polizeilicht blendet langsam."]),
        switch("announce", ["Say what they follow", "Wechsel melden"], ["A short word on the screen when the lights turn to the music, to the screen or back to the game's world.", "Eine kurze Meldung auf dem Bildschirm, wenn die Lichter zur Musik, zum Bildschirm oder zurück zur Spielwelt wechseln."]),
        switch("gradient", ["Every single light", "Jedes Licht einzeln"], ["Patterns that move across the keyboard and the strips. Off: plain, full colours.", "Muster, die über Tastatur und Streifen laufen. Aus: einfache, volle Farben."]),
        level("room_brightness", 10, ["Room brightness", "Helligkeit Raum"], ["How bright the lamps of the room get.", "Wie hell die Lampen im Raum werden."]),
        level("pc_brightness", 5, ["PC brightness", "Helligkeit PC"], ["How bright the PC's lights get.", "Wie hell die PC-Lichter werden."]),
        level("normal_brightness", 5, ["While nothing happens", "Wenn nichts passiert"], ["Time of day, radio, speed, water and the like. Police, hits and the other events stay bright.", "Tageszeit, Radio, Tempo, Wasser und Ähnliches. Polizei, Treffer und die anderen Ereignisse bleiben hell."]),
        level("ambilight_brightness", 5, ["Ambilight brightness", "Helligkeit Ambilight"], ["How bright the ambilight gets.", "Wie hell das Ambilight wird."]),
    ] },
    Page { name: ["You", "Du"], lines: &[
        switch("police", ["Police", "Polizei"], ["Red and blue, faster with more stars.", "Rot und Blau, schneller mit mehr Sternen."]),
        switch("low_health", ["Low health", "Wenig Gesundheit"], ["A red heartbeat.", "Ein roter Herzschlag."]),
        switch("hit", ["Hit", "Treffer"], ["A short amber flash.", "Ein kurzer bernsteinfarbener Blitz."]),
        switch("shots", ["Shots", "Schüsse"], ["A short pale flash when you shoot.", "Ein kurzer heller Blitz, wenn du schießt."]),
        level("shots_strength", 5, ["Shots: strength", "Schüsse: Stärke"], ["How strong the flash of a shot is.", "Wie stark der Blitz bei einem Schuss ist."]),
        switch("blasts", ["Explosions", "Explosionen"], ["A ball of fire when something explodes nearby.", "Ein Feuerball, wenn in der Nähe etwas explodiert."]),
        level("blasts_strength", 5, ["Explosions: strength", "Explosionen: Stärke"], ["How strong the ball of fire is.", "Wie stark der Feuerball ist."]),
        switch("escaped", ["Cops lost", "Polizei abgehängt"], ["A green wave from the floor to the ceiling.", "Eine grüne Welle vom Boden zur Decke."]),
        switch("dead", ["Wasted", "Wasted"], ["The room goes dark red.", "Der Raum wird dunkelrot."]),
        switch("cash", ["Money", "Geld"], ["Gold when your wallet grows.", "Gold, wenn dein Geld mehr wird."]),
        switch("character", ["Character switch", "Figurenwechsel"], ["Teal and pink circle around each other. Then Jason's teal or Lucia's pink fills the room.", "Türkis und Pink umkreisen sich. Dann füllt Jasons Türkis oder Lucias Pink den Raum."]),
    ] },
    Page { name: ["World", "Welt"], lines: &[
        switch("sky", ["Time of day", "Tageszeit"], ["The colour of the sky over Leonida, whenever nothing else plays.", "Die Farbe des Himmels über Leonida, immer wenn nichts anderes läuft."]),
        switch("neon", ["Neon nights", "Neonnächte"], ["Pink on the left, cyan on the right. At night in the game, while no radio plays.", "Pink links, Cyan rechts. Nachts im Spiel, solange kein Radio läuft."]),
        switch("radio", ["Radio colours", "Radiofarben"], ["Every station has its own colours.", "Jeder Sender hat eigene Farben."]),
        switch("speed", ["Speedometer", "Tacho"], ["The floor goes from teal to red as you speed up.", "Der Boden wechselt beim Beschleunigen von Türkis zu Rot."]),
        switch("damage", ["Engine damage", "Motorschaden"], ["Amber, then deep red, the more your engine gives up.", "Orange, dann tiefrot, je mehr der Motor aufgibt."]),
        switch("flying", ["In the air", "In der Luft"], ["Sky blue with a parachute, or high up in a helicopter or a plane.", "Himmelblau am Fallschirm oder weit oben im Hubschrauber oder Flugzeug."]),
        switch("jump", ["Big jump", "Großer Sprung"], ["Light rushes up while your car flies.", "Licht schießt nach oben, solange dein Auto fliegt."]),
        switch("water", ["Water", "Wasser"], ["Slow waves when you swim or dive.", "Langsame Wellen beim Schwimmen und Tauchen."]),
        switch("focus", ["Focus", "Fokus"], ["Violet and gold while time slows down.", "Violett und Gold, während die Zeit langsamer läuft."]),
        switch("fire", ["Fire", "Feuer"], ["Flickering when you burn.", "Flackern, wenn du brennst."]),
        switch("rain", ["Rain, wind, snow", "Regen, Wind, Schnee"], ["Cooler and darker in the rain. Gusts in a storm, pale light and flakes in the snow.", "Kühler und dunkler bei Regen. Böen bei Sturm, helles Licht und Flocken bei Schnee."]),
        switch("lightning", ["Lightning", "Blitze"], ["Single flashes of the ceiling in heavy rain.", "Einzelne Blitze an der Decke bei starkem Regen."]),
        switch("interior", ["Indoors", "Drinnen"], ["Warm light instead of the sky.", "Warmes Licht statt Himmel."]),
    ] },
    Page { name: ["About", "Info"], lines: &[
        text("version", ["Vice Lights", "Vice Lights"], ["The lights of your PC and your room follow the game. Devices, lamps and where each effect plays are set on the settings page.", "Die Lichter an PC und im Raum folgen dem Spiel. Geräte, Lampen und wo jeder Effekt spielt, stellst du auf der Einstellungsseite ein."]),
        text("menu_key", ["This menu", "Dieses Menü"], ["The key that opens and closes this menu. Change it in the settings under More.", "Die Taste, die dieses Menü öffnet und schließt. Ändern kannst du sie in den Einstellungen unter Mehr."]),
        action("settings", ["Open settings", "Einstellungen öffnen"], ["Opens the settings in your browser: devices, lamps and where each effect plays. Or type this address there yourself, on this PC.", "Öffnet die Einstellungen im Browser: Geräte, Lampen und wo jeder Effekt spielt. Oder gib diese Adresse dort selbst ein, an diesem PC."]),
    ] },
    // What the lights ask the game, call by call: see `bench`
    Page { name: ["Debug", "Debug"], lines: &[
        action("measure", ["Run the benchmark", "Benchmark starten"], ["One minute in three parts, by itself. What it finds is kept, with the mods that are loaded.", "Eine Minute in drei Teilen, von selbst. Das Ergebnis wird festgehalten, mit den geladenen Mods."]),
    ] },
];

const PLACES: [(&str, [&str; 2]); 4] = [("pc", ["PC", "PC"]), ("sky", ["Ceiling", "Decke"]), ("lamps", ["Lamps", "Lampen"]), ("floor", ["Floor", "Boden"])];

/// The settings that say where an effect plays.
const PLACE_KEYS: [&str; 24] = [
    "police_at", "low_health_at", "hit_at", "shots_at", "blasts_at", "escaped_at", "dead_at", "cash_at", "character_at", "sky_at", "neon_at", "radio_at", "speed_at", "damage_at", "flying_at", "jump_at", "water_at",
    "focus_at", "fire_at", "rain_at", "lightning_at", "interior_at", "sound_at", "ambilight_at",
];

/// The one of a line, None for a line without places. The lines of the equalizer share theirs.
fn place_key(line: &Line) -> Option<&'static str> {
    let effect = if line.key.starts_with("sound") { "sound" } else { line.key };
    PLACE_KEYS.into_iter().find(|key| key.strip_suffix("_at") == Some(effect))
}

#[derive(Clone, PartialEq, Debug)]
pub enum Shown {
    Switch(bool),
    Level(i64),
    Text(String),
}

#[derive(Clone)]
pub struct View {
    german: bool,
    page: usize,
    line: usize,
    /// The row of the pages is chosen.
    tabs: bool,
    /// The hints show the controller's buttons, a PlayStation's or an Xbox's, or the mouse's.
    pad: bool,
    playstation: bool,
    mouse: bool,
    /// Where the mouse is, in parts of the screen, once it moves.
    pointer: Option<(f32, f32)>,
    /// What is measured, on the Debug page.
    debug: Option<bench::Shown>,
    /// One for each line of the page.
    values: Vec<Shown>,
    /// Where the chosen line plays, for an effect that has places.
    places: Option<[bool; 4]>,
    /// The one of them that is chosen.
    side: Option<usize>,
    /// It is tried out.
    testing: bool,
    /// What the lights show now.
    now: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Before,
    Next,
    Close,
    /// Play the chosen effect, as "Test" in the settings does.
    Test,
}

/// A key that repeats while it is held, as in a text field.
struct Held {
    code: i32,
    press: Press,
    since: Option<Instant>,
    fired: Instant,
}

fn repeats(press: Press) -> bool {
    matches!(press, Press::Up | Press::Down | Press::Left | Press::Right)
}

/// Whether something held fires now: at once, and again and again after a moment.
fn fires(down: bool, again: bool, since: &mut Option<Instant>, fired: &mut Instant) -> bool {
    match (down, *since) {
        (false, _) => {
            *since = None;
            false
        }
        (true, None) => {
            (*since, *fired) = (Some(Instant::now()), Instant::now());
            true
        }
        (true, Some(start)) => {
            let now = again && start.elapsed() > Duration::from_millis(400) && fired.elapsed() > Duration::from_millis(90);
            if now {
                *fired = Instant::now();
            }
            now
        }
    }
}

impl Held {
    fn fires(&mut self) -> bool {
        let down = unsafe { GetAsyncKeyState(self.code) } < 0;
        fires(down, repeats(self.press), &mut self.since, &mut self.fired)
    }
}

/// The keys of the menu, as Windows numbers them: arrows, Enter, Q and E, Backspace, Esc, T.
const KEYS: [(i32, Press); 10] = [(0x26, Press::Up), (0x28, Press::Down), (0x25, Press::Left), (0x27, Press::Right), (0x0D, Press::Enter), (0x51, Press::Before), (0x45, Press::Next), (0x08, Press::Close), (0x1B, Press::Close), (0x54, Press::Test)];
/// The buttons of a controller, as XInput numbers them: the D-pad, A, B, LB, RB and Y.
/// On a PlayStation controller A is the cross, B the circle and Y the triangle.
const BUTTONS: [(u16, Press); 9] = [(0x0001, Press::Up), (0x0002, Press::Down), (0x0004, Press::Left), (0x0008, Press::Right), (0x1000, Press::Enter), (0x2000, Press::Close), (0x0100, Press::Before), (0x0200, Press::Next), (0x8000, Press::Test)];
const BUTTON_NAMES: [(&str, u16); 14] = [("up", 1), ("down", 2), ("left", 4), ("right", 8), ("menu", 0x10), ("view", 0x20), ("ls", 0x40), ("rs", 0x80), ("lb", 0x100), ("rb", 0x200), ("a", 0x1000), ("b", 0x2000), ("x", 0x4000), ("y", 0x8000)];

/// The buttons that open the menu together: "ls+rs". 0 for "none" or a name that is none.
fn buttons(text: &str) -> u16 {
    let all: Option<Vec<u16>> = text.split('+').map(|name| BUTTON_NAMES.iter().find(|b| b.0 == name.trim().to_lowercase()).map(|b| b.1)).collect();
    all.map_or(0, |bits| bits.into_iter().fold(0, |all, bit| all | bit))
}

/// Where a press came from.
#[derive(Clone, Copy, PartialEq, Debug)]
enum By {
    Keys,
    Pad,
    Mouse,
}

/// What lies at a place of the screen, in parts of it.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Over {
    Line(usize),
    Page(usize),
    /// Where the chosen effect plays, on the right.
    Place(usize),
    Nothing,
}

/// From one line to the next: closer together where a page has many.
fn pitch(lines: usize) -> f32 {
    (412.0 / lines as f32).min(41.0)
}

/// `lines`: how many the page has.
fn at(x: f32, y: f32, lines: usize) -> Over {
    let [width, height] = [0, 1].map(|i| SCREEN[i].load(std::sync::atomic::Ordering::Relaxed) as f32);
    let scale = height / 720.0;
    // as `Pen` puts things, the other way round
    let v = y * height / scale;
    let u = (x * width - (width - 1280.0 * scale) / 2.0) / scale - (368.0 - v) * LEAN;
    let row = |first: f32, pitch: f32| Some(((v - first) / pitch) as usize).filter(|_| v >= first && (v - first) % pitch < pitch.min(41.0) - 3.0);
    match (row(168.0, pitch(lines)), row(156.0, 45.0)) {
        (Some(line), _) if (318.0..700.0).contains(&u) => Over::Line(line),
        (_, Some(page)) if (146.0..308.0).contains(&u) && page < PAGES.len() => Over::Page(page),
        _ if (280.0..314.0).contains(&v) && (748.0..1138.0).contains(&u) && (u - 748.0) % 100.0 < 90.0 => Over::Place(((u - 748.0) / 100.0) as usize),
        _ => Over::Nothing,
    }
}

pub struct Menu {
    open: bool,
    page: usize,
    line: usize,
    /// The row of the pages is chosen, not a line: left and right turn the pages then.
    tabs: bool,
    /// One of the places on the right is chosen: left and right go along them, Enter switches one.
    side: Option<usize>,
    keys: Vec<Held>,
    /// The controller's buttons a moment ago, and the direction that is held.
    pad: u16,
    pad_held: [(Option<Instant>, Instant); 4],
    /// The last press and when, to take one that comes two ways only once.
    last: Option<(Press, Instant)>,
    /// The last press came from the controller, or the mouse: the hints name its buttons then.
    by_pad: bool,
    by_mouse: bool,
    pointer: Option<(f32, f32)>,
    /// Counts the ticks.
    looks: u32,
    /// Since when the buttons that open the menu are down while it is closed.
    stuck: Option<Instant>,
    closed: Option<Instant>,
    /// What was just set here, until the settings have it too.
    set: HashMap<&'static str, (Value, Instant)>,
    pub now: String,
    /// The controller is a PlayStation one.
    pub playstation: bool,
    /// The effect that is tried out, and whether the lights are still to be told.
    pub testing: Option<&'static str>,
    pub test_changed: bool,
    /// The player asked for a measurement on the Debug page.
    pub measure: bool,
    /// The player wants to see the settings page, and where it is.
    pub open_settings: bool,
    pub address: String,
    /// What happened, for the loader's log.
    pub notes: Vec<String>,
    /// What took longest in the last tick, to find what makes the game stutter.
    pub slowest: (&'static str, Duration),
}

impl Default for Menu {
    fn default() -> Self {
        let keys = KEYS.into_iter().map(|(code, press)| Held { code, press, since: None, fired: Instant::now() }).collect();
        Self { open: false, page: 0, line: 0, tabs: false, side: None, keys, pad: 0, pad_held: [(None, Instant::now()); 4], last: None, by_pad: false, by_mouse: false, pointer: None, looks: 0, stuck: None, closed: None, set: HashMap::new(), now: String::new(), playstation: false, testing: None, test_changed: false, measure: false, open_settings: false, address: String::new(), notes: vec![], slowest: ("nothing", Duration::ZERO) }
    }
}

/// "Menu: Shift + F1", None when no key opens it.
fn menu_key(data: &Value) -> Option<String> {
    let key = data["menu_key"].as_str().filter(|key| data["menu"] != false && !matches!(*key, "" | "none"))?;
    let key = vice_lights_engine::config::key_shown(key).replace('+', " + ");
    Some(format!("{}: {key}", if german(data) { "Menü" } else { "Menu" }))
}

/// What the engine says to the player, in their language, and with the key of the menu behind it.
pub fn said(text: &str, data: &Value) -> String {
    const WORDS: [(&str, &str); 3] = [
        ("Lights: Equalizer", "Lichter: Equalizer"), ("Lights: Ambilight", "Lichter: Ambilight"), ("Lights: Game world", "Lichter: Spielwelt"),
    ];
    let text = WORDS.iter().find(|w| w.0 == text && german(data)).map_or(text, |w| w.1);
    menu_key(data).map_or(text.into(), |key| format!("{text}  ·  {key}"))
}

/// What is said once when the game has started. None when no key opens the menu.
pub fn greeting(data: &Value) -> Option<String> {
    menu_key(data).map(|key| format!("Vice Lights  ·  {key}"))
}

/// The same as long as nothing was ever set up: where that is done, too.
pub fn first_greeting(data: &Value, address: &str) -> Option<String> {
    let settings = (!address.is_empty()).then(|| format!("{}: {address}", if german(data) { "Einstellungen im Browser" } else { "Settings in the browser" }));
    let said: Vec<String> = menu_key(data).into_iter().chain(settings).collect();
    (!said.is_empty()).then(|| format!("Vice Lights  ·  {}", said.join("  ·  ")))
}

fn german(data: &Value) -> bool {
    match data["language"].as_str() {
        Some("de") => true,
        Some("en") => false,
        _ => unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() & 0x3ff == 0x07 },
    }
}

impl Menu {
    fn value(&self, data: &Value, line: &Line) -> Shown {
        let saved = &data["effects"][line.key];
        let value = self.set.get(line.key).filter(|(_, at)| at.elapsed() < Duration::from_secs(2)).map_or(saved, |(v, _)| v);
        match line.kind {
            Kind::Switch => Shown::Switch(value == true),
            Kind::Level(_) => Shown::Level(value.as_i64().unwrap_or(100)),
            Kind::Text if line.key == "version" => Shown::Text(env!("CARGO_PKG_VERSION").into()),
            Kind::Text => Shown::Text(data[line.key].as_str().unwrap_or_default().to_uppercase()),
            Kind::Action if line.key == "settings" => Shown::Text(if self.address.is_empty() { "…".into() } else { self.address.clone() }),
            Kind::Action => Shown::Text("ENTER".into()), // while it runs the page says how far it is
        }
    }

    /// Whether the Debug page is open: the calls into the game are measured then.
    pub fn debugging(&self) -> bool {
        self.open && self.page == PAGES.len() - 1
    }

    /// Whether the game is to be kept from the buttons: while the menu is open, and a moment longer, so that
    /// the press that closes it does nothing in the game.
    pub fn holds_input(&self) -> bool {
        self.open || self.closed.is_some_and(|at| at.elapsed() < Duration::from_millis(300))
    }

    /// Runs one step of a tick and notes it if it was the slowest.
    fn timed<T>(&mut self, name: &'static str, step: impl FnOnce(&mut Self) -> T) -> T {
        let began = Instant::now();
        let done = step(self);
        if began.elapsed() > self.slowest.1 {
            self.slowest = (name, began.elapsed());
        }
        done
    }

    fn turn(&mut self, forward: bool) {
        self.page = (self.page + if forward { 1 } else { PAGES.len() - 1 }) % PAGES.len();
        self.line = 0;
    }

    /// Where the chosen line plays, with what was just set here.
    fn places(&self, data: &Value) -> Option<[bool; 4]> {
        let key = place_key(&PAGES[self.page].lines[self.line]).filter(|_| !self.tabs)?;
        let value = self.set.get(key).filter(|(_, at)| at.elapsed() < Duration::from_secs(2)).map_or(&data["effects"][key], |(v, _)| v);
        value.as_array().map(|at| PLACES.map(|(place, _)| at.iter().any(|p| p == place)))
    }

    /// One press. What is to be changed in the effects' settings. Up and down go through the lines and
    /// the row of the pages, so the arrows or a D-pad alone reach everything. Right on an effect that is on
    /// goes over to where it plays.
    pub fn act(&mut self, press: Press, data: &Value) -> Option<(&'static str, Value)> {
        let lines = PAGES[self.page].lines;
        let line = &lines[self.line];
        if let (Some(at), Some(mut places), Some(key)) = (self.side, self.places(data), place_key(line)) {
            match press {
                Press::Left => self.side = at.checked_sub(1),
                Press::Right => self.side = Some((at + 1).min(PLACES.len() - 1)),
                Press::Enter => {
                    places[at] = !places[at];
                    let value: Value = PLACES.iter().zip(places).filter(|p| p.1).map(|p| p.0.0).collect();
                    self.set.insert(key, (value.clone(), Instant::now()));
                    return Some((key, value));
                }
                _ => {}
            }
            if matches!(press, Press::Left | Press::Right) {
                return None;
            }
        }
        if press != Press::Test {
            self.side = None;
        }
        if press == Press::Right && self.value(data, line) == Shown::Switch(true) && self.places(data).is_some() {
            self.side = Some(0);
            return None;
        }
        if press == Press::Test {
            // the same effect once more ends it, and so does a line that is none
            self.testing = Some(line.key).filter(|key| !self.tabs && place_key(line).is_some() && self.testing != Some(key));
            self.test_changed = true;
            return None;
        }
        let sideways = matches!(press, Press::Left | Press::Right);
        if press == Press::Enter && line.kind == Kind::Action && !self.tabs {
            if line.key == "settings" {
                (self.open_settings, self.open) = (true, false); // the browser comes in front of the game
            } else {
                self.measure = true;
            }
        }
        let change = match (press, line.kind, self.value(data, line)) {
            _ if self.tabs => None,
            (Press::Enter, Kind::Switch, Shown::Switch(on)) => Some((!on).into()),
            (Press::Left | Press::Right, Kind::Switch, Shown::Switch(on)) if on != (press == Press::Right) => Some((!on).into()),
            (Press::Left | Press::Right, Kind::Level(low), Shown::Level(now)) => {
                let new = (now + if press == Press::Right { 5 } else { -5 }).clamp(low, 100);
                (new != now).then(|| new.into())
            }
            _ => None,
        };
        match press {
            Press::Up | Press::Down if self.tabs => (self.tabs, self.line) = (false, if press == Press::Up { lines.len() - 1 } else { 0 }),
            Press::Up if self.line == 0 => self.tabs = true,
            Press::Down if self.line + 1 == lines.len() => self.tabs = true,
            Press::Up => self.line -= 1,
            Press::Down => self.line += 1,
            Press::Before | Press::Next => self.turn(press == Press::Next),
            _ if sideways && self.tabs => self.turn(press == Press::Right),
            Press::Close => self.open = false,
            _ => {}
        }
        let change: Option<Value> = change;
        change.map(|value| {
            self.set.insert(line.key, (value.clone(), Instant::now()));
            (line.key, value)
        })
    }

    fn view(&self, data: &Value) -> View {
        let lines = PAGES[self.page].lines;
        View { german: german(data), page: self.page, line: self.line, tabs: self.tabs, pad: self.by_pad, playstation: self.playstation, mouse: self.by_mouse, pointer: self.pointer, debug: None, values: lines.iter().map(|l| self.value(data, l)).collect(), places: self.places(data), side: self.side, testing: self.testing == Some(lines[self.line].key), now: self.now.clone() }
    }

    /// The presses since the last tick, with whether each came from the controller, and whether the buttons
    /// that open the menu went down together.
    fn presses(&mut self, hook: Option<&ViceHook>, moves: Moves, opener: u16, opener_key: Option<(u32, u8)>) -> (Vec<(Press, By)>, bool, bool) {
        let (mut all, mut asked) = (vec![], false);
        match hook {
            // Windows repeats a held key by itself here
            Some(hook) => {
                for (key, again, held) in self.timed("ViceHook's keys", |_| hook.keys()) {
                    // The menu's own key comes only this way. While the menu is open the key alone closes it
                    if opener_key.is_some_and(|(own, with)| own == key && (self.open || held & with == with)) {
                        asked |= !again;
                    } else if let Some((_, press)) = KEYS.iter().find(|k| k.0 as u32 == key).filter(|k| !again || repeats(k.1)) {
                        all.push((*press, By::Keys));
                    }
                }
            }
            None if self.open && key::in_front() => all.extend(self.keys.iter_mut().filter_map(|k| k.fires().then_some((k.press, By::Keys)))),
            None => {}
        }
        self.point(moves, &mut all);
        let Some(hook) = hook else { return (all, false, false) };
        // A closed menu only waits for the buttons that open it: a few looks a second are enough for that
        self.looks = self.looks.wrapping_add(1);
        if !self.open && self.looks % 4 != 0 {
            return (all, false, asked);
        }
        let pad = self.timed("the controller", |_| hook.pad());
        // the left stick counts as the D-pad
        let stick = [(pad.ly > 20000, 1), (pad.ly < -20000, 2), (pad.lx < -20000, 4), (pad.lx > 20000, 8)];
        let now = stick.iter().filter(|s| s.0).fold(pad.buttons, |all, s| all | s.1);
        let new = now & !std::mem::replace(&mut self.pad, now);
        let opens = opener != 0 && now & opener == opener && new & opener != 0;
        for (i, (bit, press)) in BUTTONS.into_iter().enumerate() {
            let fired = match self.pad_held.get_mut(i) {
                Some((since, fired)) => fires(now & bit != 0, true, since, fired),
                None => new & bit != 0,
            };
            // a button of the opening combination is not also a press
            if fired && !(opens && opener & bit != 0) {
                all.push((press, By::Pad));
            }
        }
        (all, opens, asked)
    }

    /// The mouse: pointing at a line, a page or a place chooses it, a left click switches, the wheel goes up
    /// and down, a right click closes. The pointer shows with the first move, from the middle of the screen.
    fn point(&mut self, moves: Moves, all: &mut Vec<(Press, By)>) {
        if !self.open {
            self.pointer = None;
            return;
        }
        let moved = moves.x != 0.0 || moves.y != 0.0;
        if moved {
            let (x, y) = self.pointer.unwrap_or((0.5, 0.5));
            self.pointer = Some(((x + moves.x).clamp(0.0, 1.0), (y + moves.y).clamp(0.0, 1.0)));
        }
        let over = self.pointer.map(|(x, y)| at(x, y, PAGES[self.page].lines.len()));
        if let Some(over) = over.filter(|_| moved || moves.left) {
            match over {
                Over::Line(line) if line < PAGES[self.page].lines.len() => (self.tabs, self.line, self.side, self.by_mouse) = (false, line, None, true),
                Over::Page(page) if page == self.page => (self.tabs, self.side, self.by_mouse) = (true, None, true),
                Over::Place(place) if !self.tabs && place_key(&PAGES[self.page].lines[self.line]).is_some() => (self.side, self.by_mouse) = (Some(place), true),
                _ => {}
            }
        }
        let notches = moves.wheel.clamp(-3, 3);
        all.extend((0..notches.abs()).map(|_| (if notches > 0 { Press::Up } else { Press::Down }, By::Mouse)));
        if moves.left {
            match over {
                Some(Over::Page(page)) => (self.page, self.line, self.tabs, self.side, self.by_mouse) = (page, 0, true, None, true),
                Some(Over::Nothing) => {}
                Some(Over::Place(_)) if self.side.is_none() => {}
                _ => all.push((Press::Enter, By::Mouse)),
            }
        }
        if moves.right {
            all.push((Press::Close, By::Mouse));
        }
    }

    /// Once a tick of the game: reads keys and controller and tells the overlay what to show. `asked`: the
    /// menu's key was pressed. `moves`: what the mouse did. `able`: this copy drives the lights and its loader can draw. What is to be changed in the effects' settings.
    pub fn step(&mut self, data: &Value, asked: bool, moves: Moves, able: bool, hook: Option<&ViceHook>, measured: Option<bench::Shown>) -> Vec<(&'static str, Value)> {
        let able = able && data["menu"] != false;
        self.slowest = ("nothing", Duration::ZERO);
        let (presses, by_buttons, by_event) = self.presses(hook, moves, buttons(data["menu_pad"].as_str().unwrap_or_default()), key::by_events(data["menu_key"].as_str().unwrap_or_default()));
        let was = self.open;
        // With ViceHook the key is taken from its events alone. Asking Windows as well opened and closed the menu
        // over and over: the key that is still held reads as up while the menu keeps it from the game, then as down
        if by_event || by_buttons || (asked && hook.is_none()) {
            (self.open, self.by_pad, self.side) = (!self.open && able, by_buttons, None);
            self.notes.push(format!("menu asked for by {}, it may open: {able}", if by_buttons { "the controller" } else { "its key" }));
        }
        // Buttons that open the menu and never come up again would keep it shut: say so, once in a while
        let opener = buttons(data["menu_pad"].as_str().unwrap_or_default());
        if !self.open && opener != 0 && self.pad & opener == opener {
            if self.stuck.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(5) {
                self.stuck = None;
                self.notes.push(format!("the buttons that open the menu have been down for 5 s: {:#06x}", self.pad));
            }
        } else {
            self.stuck = None;
        }
        self.open &= able;
        let mut changes = vec![];
        for (press, by) in presses {
            // the same press may come both ways: from the keyboard and, through the game's bindings, as a button
            if !self.open || self.last.is_some_and(|(last, at)| by != By::Mouse && last == press && at.elapsed() < Duration::from_millis(60)) {
                // a keyboard that some mod also passes on as a controller is still a keyboard
                self.by_pad &= by != By::Keys;
                continue;
            }
            (self.last, self.by_pad, self.by_mouse) = (Some((press, Instant::now())), by == By::Pad, by == By::Mouse);
            if self.notes.len() < 12 {
                self.notes.push(format!("menu: {press:?} by {by:?}"));
            }
            changes.extend(self.act(press, data));
        }
        if !self.open && self.testing.take().is_some() {
            self.test_changed = true;
        }
        if was != self.open {
            self.closed = (!self.open).then(Instant::now);
            let from = hook.map_or("Windows: only the keyboard, and the game gets its keys too".into(), ViceHook::about);
            self.notes.push(format!("menu {}; input from {from}", if self.open { "opened" } else { "closed" }));
        }
        // A moment longer, so that the press that closes it does nothing in the game
        if let Some(hook) = hook.filter(|_| self.holds_input()) {
            self.timed("keeping input", |_| hook.block(vicehook::BLOCK_ALL));
        }
        let view = self.timed("the picture", |menu| menu.open.then(|| View { debug: measured.filter(|_| menu.debugging()), ..menu.view(data) }));
        if (view.is_some() || was)
            && let Ok(mut shown) = VIEW.try_lock()
        {
            *shown = view;
        }
        changes
    }
}

// -- drawing ---------------------------------------------------------------------------------------------

type Color = [f32; 4];
const PINK: Color = [1.0, 0.24, 0.59, 1.0];
const VIOLET: Color = [0.67, 0.36, 0.83, 1.0];
const ROSE: Color = [1.0, 0.72, 0.86, 1.0];
const INK: Color = [0.16, 0.05, 0.2, 1.0];
const WHITE: Color = [1.0, 1.0, 1.0, 1.0];
const SOFT: Color = [0.78, 0.68, 0.84, 1.0];
const PANEL: [Color; 2] = [[0.25, 0.11, 0.33, 0.94], [0.13, 0.05, 0.19, 0.94]];
const TAB: [Color; 2] = [[0.22, 0.1, 0.3, 0.95], [0.16, 0.07, 0.23, 0.95]];
const CARD: Color = [0.08, 0.03, 0.12, 0.9];
/// How far a panel leans to the right for each unit it goes up.
const LEAN: f32 = 0.134;

fn blend(a: Color, b: Color, k: f32) -> Color {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k)
}

/// Draws in the units of a screen 1280 wide and 720 high, in the middle of the real one.
struct Pen<'a> {
    d: &'a Draw,
    scale: f32,
    left: f32,
    sized: bool,
    shaded: bool,
}

impl Pen<'_> {
    fn x(&self, x: f32, y: f32) -> f32 {
        self.left + (x + (368.0 - y) * LEAN) * self.scale
    }

    /// A leaning box: `across` from left to right, or from top to bottom.
    fn slab(&self, x: f32, y: f32, w: f32, h: f32, colors: [Color; 2], across: bool) {
        let strips = (h / 3.0).ceil().max(1.0) as usize;
        for i in 0..strips {
            let top = y + h * i as f32 / strips as f32;
            let (px, py, pw, ph) = (self.x(x, top), top * self.scale, w * self.scale, h / strips as f32 * self.scale + 1.0);
            let [a, b] = if across { colors } else { [blend(colors[0], colors[1], i as f32 / strips as f32); 2] };
            if across && self.shaded {
                (self.d.rect_gradient)(self.d.ctx, px, py, pw, ph, a[0], a[1], a[2], a[3], b[0], b[1], b[2], b[3], 0);
            } else {
                let c = blend(a, b, 0.5);
                (self.d.rect)(self.d.ctx, px, py, pw, ph, c[0], c[1], c[2], c[3], 0.0);
            }
        }
    }

    /// `weight`: 0 regular, 1 semibold, 2 bold. `align`: 0 left, 1 middle, 2 right.
    fn text(&self, x: f32, y: f32, text: &str, size: f32, weight: i32, c: Color, align: i32) {
        let (px, py) = (self.x(x, y + size / 2.0), y * self.scale);
        if self.sized {
            (self.d.text_px)(self.d.ctx, px, py, text.into(), size * self.scale, weight, c[0], c[1], c[2], c[3], align);
        } else {
            (self.d.text)(self.d.ctx, px, py, text.into(), size * self.scale / 16.0, c[0], c[1], c[2], c[3], align);
        }
    }

    /// A plain box that does not lean, for the bars of a picture.
    fn bar(&self, x: f32, y: f32, w: f32, h: f32, c: Color) {
        (self.d.rect)(self.d.ctx, self.x(x, y + h / 2.0), y * self.scale, w * self.scale, h * self.scale, c[0], c[1], c[2], c[3], 0.0);
    }

    /// Text in lines of at most `width` letters. The y below the last one.
    fn lines(&self, x: f32, mut y: f32, text: &str, width: usize, size: f32, c: Color) -> f32 {
        let mut line = String::new();
        for word in text.split(' ').chain([""]) {
            if word.is_empty() || line.chars().count() + word.chars().count() + 1 > width {
                self.text(x, y, &line, size, 0, c, 0);
                (y, line) = (y + size * 1.45, String::new());
            }
            line = if line.is_empty() { word.into() } else { format!("{line} {word}") };
        }
        y
    }
}

/// Runs on the thread that draws.
pub fn draw(d: &Draw, v: &View) {
    let has = |offset: usize| d.size as usize >= offset + size_of::<*const ()>();
    let scale = d.height / 720.0;
    SCREEN[0].store(d.width as u32, std::sync::atomic::Ordering::Relaxed);
    SCREEN[1].store(d.height as u32, std::sync::atomic::Ordering::Relaxed);
    let pen = Pen { d, scale, left: (d.width - 1280.0 * scale) / 2.0, sized: has(std::mem::offset_of!(Draw, measure_px)), shaded: has(std::mem::offset_of!(Draw, rect_gradient)) };
    let word = |pair: [&'static str; 2]| pair[usize::from(v.german)];
    let (page, lines) = (&PAGES[v.page], PAGES[v.page].lines);
    let chosen = &lines[v.line.min(lines.len() - 1)];
    // the title
    pen.slab(172.0, 80.0, 300.0, 54.0, [PINK, VIOLET], true);
    pen.text(196.0, 91.0, "VICE LIGHTS", 30.0, 2, WHITE, 0);
    pen.text(486.0, 114.0, &format!("RGB FOR VICE CITY  ·  {}", env!("CARGO_PKG_VERSION")), 13.0, 1, WHITE, 0);
    // the pages
    for (i, p) in PAGES.iter().enumerate() {
        let y = 156.0 + 45.0 * i as f32;
        let on = i == v.page;
        if on && v.tabs {
            pen.slab(146.0, y, 162.0, 38.0, [PINK, VIOLET], true);
        } else {
            pen.slab(if on { 152.0 } else { 160.0 }, y, if on { 156.0 } else { 148.0 }, 38.0, if on { [ROSE; 2] } else { TAB }, false);
        }
        pen.text(174.0, y + 9.0, word(p.name), 17.0, 2, if on && !v.tabs { INK } else { WHITE }, 0);
    }
    // the lines
    pen.slab(315.0, 156.0, 388.0, 424.0, PANEL, false);
    pen.slab(315.0, 156.0, 388.0, 3.0, [PINK, VIOLET], true);
    if let Some(debug) = &v.debug {
        measured(&pen, v, debug);
    }
    for (i, (line, value)) in lines.iter().zip(&v.values).enumerate() {
        let step = pitch(lines.len());
        let (y, on) = (168.0 + step * i as f32, i == v.line && !v.tabs);
        if on {
            pen.slab(318.0, y, 382.0, step - 3.0, [PINK, VIOLET], true);
        } else {
            pen.slab(330.0, y + step - 2.0, 358.0, 1.0, [[1.0, 1.0, 1.0, 0.1]; 2], false);
        }
        let y = y + (step - 41.0) / 2.0; // what follows is made for the widest step
        pen.text(336.0, y + 9.0, word(line.name), 17.0, 2, WHITE, 0);
        match value {
            Shown::Switch(now) => {
                for (x, label, lit) in [(606.0, word(["OFF", "AUS"]), !now), (646.0, word(["ON", "AN"]), *now)] {
                    pen.slab(x, y + 7.0, 40.0, 24.0, [if lit { ROSE } else { [0.1, 0.04, 0.14, 0.85] }; 2], false);
                    pen.text(x + 20.0, y + 12.0, label, 12.0, 2, if lit { INK } else { SOFT }, 1);
                }
            }
            Shown::Level(now) => pen.text(684.0, y + 9.0, &format!("<  {now} %  >"), 17.0, 1, if on { WHITE } else { ROSE }, 2),
            Shown::Text(now) => pen.text(684.0, y + 10.0, now, 15.0, 1, if on { WHITE } else { ROSE }, 2),
        }
    }
    if v.debug.is_some() {
        return;
    }
    // what the chosen line does
    pen.slab(715.0, 156.0, 455.0, 424.0, PANEL, false);
    pen.slab(715.0, 156.0, 455.0, 3.0, [PINK, VIOLET], true);
    if v.tabs {
        pen.text(738.0, 176.0, &word(page.name).to_uppercase(), 24.0, 2, WHITE, 0);
        pen.text(738.0, 208.0, word(["Page", "Seite"]), 14.0, 1, ROSE, 0);
        pen.lines(736.0, 250.0, word(["Left and right turn the pages. Up and down go to the lines.", "Links und rechts blättern durch die Seiten. Hoch und runter gehen zu den Zeilen."]), 50, 15.0, WHITE);
        hints(&pen, v);
        return;
    }
    pen.text(738.0, 176.0, &word(chosen.name).to_uppercase(), 24.0, 2, WHITE, 0);
    pen.text(738.0, 208.0, word(page.name), 14.0, 1, ROSE, 0);
    pen.slab(729.0, 238.0, 427.0, 108.0, [CARD; 2], false);
    pen.slab(729.0, 238.0, 4.0, 108.0, [ROSE; 2], false);
    match (v.places, v.values.get(v.line)) {
        (Some(places), _) => {
            pen.text(748.0, 250.0, word(["PLAYS ON", "SPIELT AUF"]), 12.0, 1, SOFT, 0);
            pen.text(1138.0, 250.0, word(if v.side.is_some() { ["LEFT: BACK", "LINKS: ZURÜCK"] } else { ["RIGHT: CHANGE", "RECHTS: ÄNDERN"] }), 12.0, 1, ROSE, 2);
            let wide = icon(&pen, 748.0, 329.0, if v.pad { v.button(8) } else { Icon::Key("T") });
            let test = if v.testing { ["TEST RUNNING, ONCE MORE STOPS IT", "TEST LÄUFT, NOCHMAL STOPPT IHN"] } else { ["TEST", "TESTEN"] };
            pen.text(754.0 + wide, 322.5, word(test), 12.0, if v.testing { 2 } else { 1 }, ROSE, 0);
            for (i, ((_, name), there)) in PLACES.iter().zip(places).enumerate() {
                let x = 748.0 + 100.0 * i as f32;
                if v.side == Some(i) {
                    pen.slab(x - 4.0, 276.0, 98.0, 42.0, [PINK, VIOLET], true);
                }
                pen.slab(x, 280.0, 90.0, 34.0, [if there { ROSE } else { [0.2, 0.1, 0.27, 0.9] }; 2], false);
                pen.text(x + 45.0, 289.0, word(*name), 14.0, 2, if there { INK } else { [0.5, 0.42, 0.56, 1.0] }, 1);
            }
        }
        (None, Some(Shown::Level(now))) => {
            pen.text(748.0, 250.0, word(["BRIGHTNESS", "HELLIGKEIT"]), 12.0, 1, SOFT, 0);
            for i in 0..20 {
                let lit = (i + 1) * 5 <= *now;
                pen.slab(748.0 + 19.5 * i as f32, 282.0, 14.0, 30.0, [if lit { blend(PINK, VIOLET, i as f32 / 19.0) } else { [0.2, 0.1, 0.27, 0.9] }; 2], false);
            }
        }
        (None, Some(Shown::Switch(now))) => {
            pen.text(748.0, 250.0, word(["NOW", "JETZT"]), 12.0, 1, SOFT, 0);
            pen.text(748.0, 276.0, word(if *now { ["ON", "AN"] } else { ["OFF", "AUS"] }), 34.0, 2, if *now { ROSE } else { SOFT }, 0);
        }
        (None, Some(Shown::Text(now))) => {
            pen.text(748.0, 250.0, word(match chosen.key { "version" => ["VERSION", "VERSION"], "settings" => ["ADDRESS", "ADRESSE"], _ => ["KEY", "TASTE"] }), 12.0, 1, SOFT, 0);
            pen.text(748.0, 276.0, now, 34.0, 2, ROSE, 0);
        }
        _ => {}
    }
    let below = pen.lines(736.0, 364.0, word(chosen.about), 50, 15.0, WHITE);
    if !v.now.is_empty() {
        pen.text(730.0, below.max(480.0) + 46.0, &format!("{}  {}", word(["THE LIGHTS SHOW NOW:", "DIE LICHTER ZEIGEN GERADE:"]), v.now.to_uppercase()), 13.0, 1, ROSE, 0);
    }
    hints(&pen, v);
}

/// A time as a colour: fine, noticeable, and long enough to be seen as a stutter.
fn heat(ms: f32) -> Color {
    if ms < 0.5 { [0.35, 0.9, 0.6, 1.0] } else if ms < 5.0 { [1.0, 0.8, 0.3, 1.0] } else { [1.0, 0.35, 0.4, 1.0] }
}

/// The Debug page: under its one line every call into the game with its times, and on the right the last
/// calls of the first one and the times between the game's frames, as bars.
fn measured(pen: &Pen, v: &View, debug: &bench::Shown) {
    let word = |pair: [&'static str; 2]| pair[usize::from(v.german)];
    let dark: Color = [0.08, 0.03, 0.12, 0.9];
    // 0.001 ms to 100 ms, each step ten times the one before
    let part = |ms: f32| ((ms.max(0.001).log10() + 3.0) / 5.0).clamp(0.0, 1.0);
    for (i, (name, last, usual, longest)) in debug.calls.iter().enumerate() {
        let y = 168.0 + 41.0 * (i + 1) as f32;
        pen.text(336.0, y + 2.0, name.rsplit("::").next().unwrap_or(name), 13.0, 2, WHITE, 0);
        pen.text(684.0, y + 2.0, &format!("{last:.2}   Ø {usual:.2}   max {longest:.1} ms"), 12.0, 1, heat(*usual), 2);
        pen.bar(336.0, y + 24.0, 348.0, 6.0, dark);
        pen.bar(336.0, y + 24.0, 348.0 * part(*usual), 6.0, heat(*usual));
        pen.bar(336.0 + 348.0 * part(*longest) - 2.0, y + 21.0, 2.0, 12.0, heat(*longest));
    }
    pen.slab(715.0, 156.0, 455.0, 424.0, PANEL, false);
    pen.slab(715.0, 156.0, 455.0, 3.0, [PINK, VIOLET], true);
    pen.text(738.0, 176.0, "DEBUG", 24.0, 2, WHITE, 0);
    pen.text(738.0, 208.0, word(["What the lights ask the game, call by call", "Was die Lichter das Spiel fragen, Abfrage für Abfrage"]), 14.0, 1, ROSE, 0);
    let chart = |y: f32, h: f32, title: &str, times: &[f32], least: f32, colour: &dyn Fn(f32) -> Color| {
        let most = times.iter().copied().fold(least, f32::max);
        pen.text(738.0, y, title, 12.0, 1, SOFT, 0);
        pen.text(1150.0, y, &format!("max {most:.1} ms"), 12.0, 1, SOFT, 2);
        pen.bar(736.0, y + 18.0, 416.0, h, dark);
        let wide = 416.0 / 120.0;
        for (i, ms) in times.iter().enumerate() {
            let tall = (h * ms / most).max(1.0);
            pen.bar(736.0 + wide * i as f32, y + 18.0 + h - tall, wide - 0.6, tall, colour(*ms));
        }
    };
    let first = debug.calls.first().map_or("", |c| c.0.rsplit("::").next().unwrap_or(c.0));
    chart(236.0, 70.0, &format!("{first}: ms {}", word(["per call", "je Abfrage"])), &debug.chart, 1.0, &heat);
    // A frame is long when it takes much longer than the usual one, whatever the frame rate is
    let mut sorted = debug.frames.clone();
    sorted.sort_by(f32::total_cmp);
    let usual = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
    let late = |ms: f32| if ms > usual * 1.5 { heat(9.0) } else if ms > usual * 1.2 { heat(1.0) } else { heat(0.0) };
    chart(336.0, 70.0, word(["Time between the game's frames: ms", "Zeit zwischen den Bildern des Spiels: ms"]), &debug.frames, 40.0, &late);
    let mut y = 440.0;
    let parts = [["every call in every frame", "jede Abfrage in jedem Bild"], ["without PLAYER_PED_ID", "ohne PLAYER_PED_ID"], ["no call at all", "ganz ohne Abfragen"]];
    if let Some((part, seconds)) = debug.part {
        pen.text(738.0, y, &format!("{} {part}/3: {}, {seconds} s", word(["Part", "Teil"]), word(parts[(part - 1).min(2)])), 15.0, 2, ROSE, 0);
        y += 26.0;
    }
    for line in &debug.result {
        pen.text(738.0, y, line, 13.0, 1, WHITE, 0);
        y += 19.0;
    }
    // what ViceHook itself counts for each of its plugins, the longest first
    if !debug.plugins.is_empty() && y < 520.0 {
        pen.text(738.0, y + 2.0, word(["ViceHook's plugins, ms of a frame: usual / longest", "ViceHooks Plugins, ms je Bild: üblich / längste"]), 12.0, 1, SOFT, 0);
        for (name, usual, most) in debug.plugins.iter().take(((548.0 - y) / 18.0) as usize) {
            y += 18.0;
            pen.text(738.0, y + 2.0, name, 13.0, 1, WHITE, 0);
            pen.text(1150.0, y + 2.0, &format!("{usual:.2} / {most:.1}"), 13.0, 1, heat(*most), 2);
        }
    } else if debug.part.is_none() && debug.result.is_empty() {
        pen.lines(736.0, y, word(["While this page is open, every call is made in every frame.", "Solange diese Seite offen ist, wird jede Abfrage in jedem Bild gestellt."]), 50, 14.0, WHITE);
    }
    hints(pen, v);
}

/// What to press, for the keyboard or the controller, whichever was used last.
fn hints(pen: &Pen, v: &View) {
    let word = |pair: [&'static str; 2]| pair[usize::from(v.german)];
    pen.slab(255.0, 592.0, 862.0, 32.0, [[0.16, 0.07, 0.23, 0.95]; 2], false);
    if let Some((x, y)) = v.pointer {
        let (x, y) = (x * pen.d.width, y * pen.d.height);
        (pen.d.rect)(pen.d.ctx, x - 7.0, y - 7.0, 14.0, 14.0, 0.1, 0.03, 0.14, 0.9, 7.0);
        (pen.d.rect)(pen.d.ctx, x - 4.5, y - 4.5, 9.0, 9.0, 1.0, 1.0, 1.0, 1.0, 4.5);
    }
    let close = ["Close", "Schließen"];
    let keys = if v.mouse {
        [(Icon::Click(false), ["Switch", "Schalten"]), (Icon::Wheel, ["Choose", "Wählen"]), (Icon::Key("T"), ["Test", "Testen"]), (Icon::Click(true), close)]
    } else if v.pad {
        [(v.button(1), ["Switch", "Schalten"]), (Icon::Cross, ["Choose, change", "Wählen, ändern"]), (v.button(8), ["Test", "Testen"]), (v.button(2), close)]
    } else {
        [(Icon::Enter, ["Switch", "Schalten"]), (Icon::Arrows, ["Choose, change", "Wählen, ändern"]), (Icon::Key("T"), ["Test", "Testen"]), (Icon::Key("ESC"), close)]
    };
    for (x, (sign, what)) in [282.0, 440.0, 690.0, 850.0].into_iter().zip(keys) {
        let wide = icon(pen, x, 608.0, sign);
        pen.text(x + wide + 9.0, 600.5, word(what), 14.0, 1, WHITE, 0);
    }
}

/// What is to be pressed, as a picture.
#[derive(Clone, Copy)]
enum Icon {
    /// A key with its name on it.
    Key(&'static str),
    Enter,
    Arrows,
    /// The mouse with its left or, true, its right button; and with its wheel.
    Click(bool),
    Wheel,
    /// The D-pad.
    Cross,
    /// A button of a PlayStation controller: 1 cross, 2 circle, 8 triangle; and of an Xbox one: A, B, Y.
    Sign(u8),
    Letter(u8),
}

impl View {
    fn button(&self, which: u8) -> Icon {
        if self.playstation { Icon::Sign(which) } else { Icon::Letter(which) }
    }
}

/// Draws it with its left edge at `x` and its middle at `y`. How wide it is.
fn icon(pen: &Pen, x: f32, y: f32, what: Icon) -> f32 {
    const CAP: Color = [0.93, 0.9, 0.96, 1.0];
    const BACK: Color = [0.07, 0.03, 0.1, 1.0];
    let (d, s) = (pen.d, pen.scale);
    // from here on in the units of the menu, from the left edge and the middle
    let (left, middle) = (pen.x(x, y), y * s);
    let bar = |x: f32, y: f32, w: f32, h: f32, c: Color, round: f32| (d.rect)(d.ctx, left + x * s, middle + y * s, w * s, h * s, c[0], c[1], c[2], c[3], round * s);
    // ViceHook (0.30.0) takes the thickness of a line, in pixels, for a share of the screen's height: every line
    // became a bar across the whole screen. Its table has no gradient; there lines are made of small boxes.
    let line = |a: (f32, f32), b: (f32, f32), c: Color, thick: f32| {
        if pen.shaded {
            return (d.line)(d.ctx, left + a.0 * s, middle + a.1 * s, left + b.0 * s, middle + b.1 * s, c[0], c[1], c[2], c[3], thick * s);
        }
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        if dx == 0.0 || dy == 0.0 {
            let (w, h) = if dx == 0.0 { (thick, dy.abs()) } else { (dx.abs(), thick) };
            return bar((a.0 + b.0 - w) / 2.0, (a.1 + b.1 - h) / 2.0, w, h, c, 0.0);
        }
        let steps = (dx.hypot(dy) / (thick * 0.4)).ceil();
        for i in 0..=steps as i32 {
            let k = i as f32 / steps;
            bar(a.0 + dx * k - thick / 2.0, a.1 + dy * k - thick / 2.0, thick, thick, c, 0.0);
        }
    };
    let ring = |x: f32, y: f32, w: f32, h: f32, c: Color, round: f32, thick: f32| {
        if pen.shaded {
            return (d.outline)(d.ctx, left + x * s, middle + y * s, w * s, h * s, c[0], c[1], c[2], c[3], round * s, thick * s);
        }
        let round = round.min(w / 2.0).min(h / 2.0);
        let at = |i: usize| {
            let (corner, turn) = (i / 7 % 4, (i / 7 * 90 + i % 7 * 15) as f32);
            let (sin, cos) = turn.to_radians().sin_cos();
            let (cx, cy) = (if matches!(corner, 0 | 3) { x + w - round } else { x + round }, if corner < 2 { y + h - round } else { y + round });
            (cx + cos * round, cy + sin * round)
        };
        (0..28).for_each(|i| line(at(i), at(i + 1), c, thick));
    };
    let cap = |x: f32, w: f32| {
        bar(x, -10.0, w, 21.0, [0.55, 0.45, 0.62, 1.0], 4.0); // its lower edge
        bar(x, -11.0, w, 20.0, CAP, 4.0);
    };
    match what {
        Icon::Key(name) => {
            let w = (name.len() as f32 * 9.0 + 10.0).max(22.0);
            cap(0.0, w);
            pen.text(x + w / 2.0, y - 7.5, name, 13.0, 2, INK, 1);
            w
        }
        Icon::Enter => {
            cap(0.0, 32.0);
            line((23.0, -6.0), (23.0, 0.5), INK, 2.0);
            line((24.0, 0.5), (9.0, 0.5), INK, 2.0);
            line((9.0, 0.5), (13.0, -3.5), INK, 2.0);
            line((9.0, 0.5), (13.0, 4.5), INK, 2.0);
            32.0
        }
        Icon::Arrows => {
            for (i, (dx, dy)) in [(-1.0, 0.0), (0.0, -1.0), (0.0, 1.0), (1.0, 0.0)].into_iter().enumerate() {
                let at = 23.0 * i as f32;
                cap(at, 21.0);
                let (cx, cy) = (at + 10.5, -1.0);
                let tip = (cx + dx * 5.0, cy + dy * 5.0);
                line((cx - dx * 5.0, cy - dy * 5.0), tip, INK, 2.0);
                line(tip, (tip.0 - dx * 4.0 + dy * 4.0, tip.1 - dy * 4.0 + dx * 4.0), INK, 2.0);
                line(tip, (tip.0 - dx * 4.0 - dy * 4.0, tip.1 - dy * 4.0 - dx * 4.0), INK, 2.0);
            }
            90.0
        }
        Icon::Click(_) | Icon::Wheel => {
            bar(0.0, -12.0, 17.0, 24.0, BACK, 8.0);
            if let Icon::Click(right) = what {
                bar(if right { 9.0 } else { 1.0 }, -11.0, 7.0, 10.0, PINK, 4.0);
            }
            ring(0.0, -12.0, 17.0, 24.0, CAP, 8.0, 1.6);
            line((0.5, -0.5), (16.5, -0.5), CAP, 1.4);
            line((8.5, -11.5), (8.5, -0.5), CAP, 1.4);
            if let Icon::Wheel = what {
                bar(6.0, -9.5, 5.0, 8.0, PINK, 2.5);
            }
            17.0
        }
        Icon::Cross => {
            bar(0.0, -4.0, 24.0, 8.0, CAP, 2.0);
            bar(8.0, -12.0, 8.0, 24.0, CAP, 2.0);
            bar(9.5, -2.5, 5.0, 5.0, [0.55, 0.45, 0.62, 1.0], 2.5);
            24.0
        }
        Icon::Sign(which) => {
            bar(0.0, -12.0, 24.0, 24.0, BACK, 12.0);
            ring(0.0, -12.0, 24.0, 24.0, [0.45, 0.36, 0.52, 1.0], 12.0, 1.2);
            match which {
                1 => {
                    let blue = [0.55, 0.72, 1.0, 1.0];
                    line((7.0, -5.0), (17.0, 5.0), blue, 2.2);
                    line((17.0, -5.0), (7.0, 5.0), blue, 2.2);
                }
                2 => ring(6.0, -6.0, 12.0, 12.0, [1.0, 0.42, 0.48, 1.0], 6.0, 2.2),
                _ => {
                    let green = [0.35, 0.9, 0.72, 1.0];
                    for (a, b) in [((12.0, -6.5), (18.0, 4.0)), ((18.4, 4.0), (5.6, 4.0)), ((6.0, 4.0), (12.0, -6.5))] {
                        line(a, b, green, 2.2);
                    }
                }
            }
            24.0
        }
        Icon::Letter(which) => {
            let (letter, c): (&str, Color) = match which {
                1 => ("A", [0.45, 0.85, 0.35, 1.0]),
                2 => ("B", [1.0, 0.38, 0.35, 1.0]),
                _ => ("Y", [1.0, 0.8, 0.25, 1.0]),
            };
            bar(0.0, -12.0, 24.0, 24.0, BACK, 12.0);
            ring(0.0, -12.0, 24.0, 24.0, c, 12.0, 1.4);
            pen.text(x + 12.0, y - 7.5, letter, 15.0, 2, c, 1);
            24.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use vice_lights_engine::lock;

    #[test]
    fn every_line_is_a_setting_and_presses_change_it() {
        let data = vice_lights_engine::config::defaults();
        for line in PAGES.iter().flat_map(|p| p.lines) {
            let there = match line.kind {
                Kind::Action => true,
                Kind::Text => line.key == "version" || data[line.key].is_string(),
                _ => !data["effects"][line.key].is_null(),
            };
            assert!(there, "{} is no setting", line.key);
        }
        let mut menu = Menu::default();
        assert_eq!(PAGES[0].lines.iter().take(5).map(|l| l.key).collect::<Vec<_>>(), ["sound", "sound_radio", "sound_indoors", "ambilight", "enabled"]);
        menu.line = 4;
        assert_eq!(menu.act(Press::Enter, &data), Some(("enabled", json!(false))));
        assert_eq!(menu.value(&data, &PAGES[0].lines[4]), Shown::Switch(false)); // shown at once
        assert_eq!(menu.act(Press::Left, &data), None); // off already
        assert_eq!(menu.act(Press::Right, &data), Some(("enabled", json!(true))));
        // up from the first line chooses the row of the pages, where left and right turn them
        menu.line = 0;
        assert_eq!((menu.act(Press::Up, &data), menu.tabs), (None, true));
        assert_eq!((menu.act(Press::Enter, &data), menu.act(Press::Right, &data), menu.page), (None, None, 1));
        assert_eq!((menu.act(Press::Left, &data), menu.page, menu.view(&data).places), (None, 0, None));
        assert_eq!((menu.act(Press::Up, &data), menu.tabs, menu.line), (None, false, PAGES[0].lines.len() - 1));
        assert_eq!(menu.act(Press::Left, &data), Some(("ambilight_brightness", json!(95))));
        assert_eq!(menu.act(Press::Right, &data), Some(("ambilight_brightness", json!(100))));
        assert_eq!(menu.act(Press::Right, &data), None); // not above 100
        assert_eq!((menu.act(Press::Before, &data), menu.page, menu.line), (None, PAGES.len() - 1, 0));
        assert_eq!(menu.act(Press::Enter, &data), None); // nothing to switch on the last page
        menu.act(Press::Next, &data);
        menu.act(Press::Next, &data);
        assert_eq!(menu.view(&data).places, Some([true, true, true, true])); // the police
        // right on an effect that is on goes over to its places, where Enter switches one; left goes back
        assert_eq!((menu.act(Press::Right, &data), menu.side), (None, Some(0)));
        assert_eq!((menu.act(Press::Right, &data), menu.act(Press::Enter, &data)), (None, Some(("police_at", json!(["pc", "lamps", "floor"])))));
        assert_eq!(menu.view(&data).places, Some([true, false, true, true])); // shown at once
        assert_eq!((menu.act(Press::Enter, &data), menu.side), (Some(("police_at", json!(["pc", "sky", "lamps", "floor"]))), Some(1)));
        (0..2).for_each(|_| assert_eq!(menu.act(Press::Left, &data), None));
        assert_eq!((menu.side, menu.act(Press::Left, &data)), (None, Some(("police", json!(false))))); // on the line again
        assert_eq!((menu.act(Press::Right, &data), menu.side), (Some(("police", json!(true))), None)); // on first
        menu.act(Press::Right, &data);
        // trying it out leaves the place chosen; the same once more ends it; closing always closes
        assert_eq!((menu.act(Press::Test, &data), menu.testing, menu.side, menu.view(&data).testing), (None, Some("police"), Some(0), true));
        assert_eq!((menu.act(Press::Test, &data), menu.testing, std::mem::take(&mut menu.test_changed)), (None, None, true));
        menu.open = true;
        assert_eq!((menu.act(Press::Close, &data), menu.open), (None, false));
        menu.act(Press::Right, &data);
        assert_eq!((menu.act(Press::Down, &data), menu.side, menu.line), (None, None, 1));
        menu.open = false;
        assert!(PLACE_KEYS.iter().all(|key| data["effects"][*key].is_array() && PAGES.iter().flat_map(|p| p.lines).any(|l| place_key(l) == Some(*key))));
        assert_eq!(menu.view(&json!({"language": "de"})).german, true);
        let german = json!({"language": "de", "menu": true, "menu_key": "shift+f1"});
        assert_eq!((said("Lights: Ambilight", &german), said("something else", &json!({"language": "en", "menu_key": "f9"}))), ("Lichter: Ambilight  ·  Menü: Shift + F1".into(), "something else  ·  Menu: F9".into()));
        assert_eq!((said("Lights: Ambilight", &json!({"language": "en", "menu_key": "none"})), greeting(&german).as_deref()), ("Lights: Ambilight".into(), Some("Vice Lights  ·  Menü: Shift + F1")));
        assert_eq!((greeting(&json!({"menu": false, "menu_key": "f9"})), greeting(&json!({"menu": true, "menu_key": "none"}))), (None, None));
        let english = json!({"language": "en", "menu_key": "none"});
        assert_eq!((first_greeting(&german, "127.0.0.1:1").as_deref(), first_greeting(&english, "")), (Some("Vice Lights  ·  Menü: Shift + F1  ·  Einstellungen im Browser: 127.0.0.1:1"), None));
        assert_eq!(first_greeting(&english, "127.0.0.1:1").as_deref(), Some("Vice Lights  ·  Settings in the browser: 127.0.0.1:1")); // also without a key
        assert_eq!((buttons("LS+RS"), buttons("rb + ls"), buttons("lb+rb+down"), buttons("none"), buttons("ls+fire")), (0xC0, 0x240, 0x302, 0, 0));
        // what the mouse points at, on a screen of 1280 by 720
        let part = |x: f32, y: f32| at(x / 1280.0, y / 720.0, 10);
        assert_eq!((at(330.0 / 1280.0, 560.0 / 720.0, 13), pitch(13) * 13.0 <= 412.0), (Over::Line(12), true)); // a page with many lines
        assert_eq!((part(336.0 + 26.0, 176.0), part(330.0, 176.0 + 5.0 * 41.0), part(700.0, 500.0)), (Over::Line(0), Over::Line(5), Over::Nothing));
        assert_eq!((part(805.0, 297.0), part(1105.0, 297.0), part(852.0, 297.0)), (Over::Place(0), Over::Place(3), Over::Nothing));
        assert_eq!((part(200.0, 170.0), part(180.0, 170.0 + 2.0 * 45.0), part(200.0, 199.0), part(900.0, 450.0)), (Over::Page(0), Over::Page(2), Over::Nothing, Over::Nothing));
        // without ViceHook and with the game not in front nothing is read, and nothing opens
        assert!(menu.step(&data, false, Moves::default(), true, None, None).is_empty() && !menu.open);
    }

    /// With a stand-in for ViceHook.dll, see examples/fakehook.rs: controller, keyboard and mouse reach the menu,
    /// and the game is kept from them.
    #[test]
    #[ignore]
    fn keys_controller_and_mouse_come_through_vicehook() {
        let path = std::env::var_os("VICE_LIGHTS_FAKE_HOOK").expect("VICE_LIGHTS_FAKE_HOOK names the stand-in");
        let lib = vice_lights_engine::win::Library::load(std::path::Path::new(&path)).unwrap();
        let (buttons, key, state): (extern "C" fn(u32), extern "C" fn(u32, i32), extern "C" fn() -> u32) =
            unsafe { (lib.get(c"fake_buttons").unwrap(), lib.get(c"fake_key").unwrap(), lib.get(c"fake_state").unwrap()) };
        let hook = ViceHook::find().unwrap();
        assert_eq!(state(), 0x100);
        let said: extern "C" fn() -> u32 = unsafe { lib.get(c"fake_said").unwrap() };
        assert!(hook.notify("Vice Lights Menü") && said() == 17); // UTF-8
        assert_eq!(hook.plugins(), [("Quick.asi".to_string(), 1.5, 9.0)]); // the one that did not load is left out
        let mut data = vice_lights_engine::config::defaults();
        assert_eq!(super::buttons(data["menu_pad"].as_str().unwrap()), 0); // not unless the user wants it
        data["menu_pad"] = "ls+rs".into();
        let mut menu = Menu::default();
        let with = |menu: &mut Menu, moves: Moves| {
            std::thread::sleep(Duration::from_millis(70)); // as a player presses: not twice within a moment
            menu.step(&data, false, moves, true, Some(&hook), None)
        };
        let step = |menu: &mut Menu| with(menu, Moves::default());
        assert!(step(&mut menu).is_empty() && !menu.open);
        buttons(0xC0); // both sticks pressed, and held for a moment
        (0..4).for_each(|_| drop(step(&mut menu)));
        assert!(menu.open && menu.by_pad);
        buttons(0);
        buttons(2);
        key(0xCC, 0); // the D-pad down, as a key
        assert_eq!((step(&mut menu), menu.line, menu.by_pad), (vec![], 1, true));
        buttons(0);
        key(0xCC, 1);
        key(0x28, 0); // the arrow down
        assert_eq!((step(&mut menu), menu.line, menu.by_pad), (vec![], 2, false));
        // The wheel towards the player, and a click before the mouse ever moved: the chosen line
        assert_eq!((with(&mut menu, Moves { wheel: -1, ..Default::default() }), menu.line, menu.by_mouse, menu.pointer), (vec![], 3, true, None));
        assert_eq!(with(&mut menu, Moves { left: true, ..Default::default() }), vec![("ambilight", json!(true))]); // the fourth line of the first page
        // A mouse that moves points: at the first line, then at the third page, which a click opens
        assert_eq!((with(&mut menu, Moves { x: 0.283 - 0.5, y: 0.25 - 0.5, ..Default::default() }), menu.line, menu.pointer.is_some()), (vec![], 0, true));
        assert_eq!((with(&mut menu, Moves { x: 0.15 - 0.283, y: 0.365 - 0.25, left: true, ..Default::default() }), menu.page, menu.tabs), (vec![], 2, true));
        buttons(0x1000);
        key(0xC3, 0); // A does nothing on the row of the pages
        assert_eq!((step(&mut menu), menu.open), (vec![], true));
        buttons(0x2000);
        key(0xC4, 0); // B closes
        assert_eq!((step(&mut menu), menu.open), (vec![], false));
        // and it opens once more, though no button was ever told to have come up
        buttons(0);
        (0..4).for_each(|_| drop(step(&mut menu)));
        buttons(0xC0);
        (0..4).for_each(|_| drop(step(&mut menu)));
        assert!(menu.open);
        buttons(0);
        key(0x08, 0); // Backspace
        assert_eq!((step(&mut menu), menu.open), (vec![], false));
        // Its own key, End by the defaults: every press turns it over once, however long it is held and whatever
        // Windows says of it meanwhile
        for open in [true, false, true, false] {
            key(0x23, 0);
            assert_eq!((step(&mut menu), menu.open), (vec![], open));
            for _ in 0..3 {
                assert!(menu.step(&data, true, Moves::default(), true, Some(&hook), None).is_empty() && menu.open == open);
            }
            key(0x23, 1);
        }
        // With Shift: not without it. Esc closes, and the circle; the triangle tries out
        data["menu_key"] = "shift+f1".into();
        let step = |menu: &mut Menu| {
            std::thread::sleep(Duration::from_millis(70));
            menu.step(&data, false, Moves::default(), true, Some(&hook), None)
        };
        key(0x70, 0);
        assert!(step(&mut menu).is_empty() && !menu.open);
        key(0x10, 0);
        key(0x70, 0);
        assert!(step(&mut menu).is_empty() && menu.open);
        key(0x10, 1);
        (menu.tabs, menu.line, menu.page) = (false, 0, 1);
        buttons(0x8000);
        assert!(step(&mut menu).is_empty() && menu.testing == Some("police"));
        buttons(0);
        key(0x1B, 0);
        assert!(step(&mut menu).is_empty() && !menu.open && menu.testing.is_none() && menu.test_changed);
        assert_eq!(state(), 0x100 | vicehook::BLOCK_ALL);
        assert!(menu.notes.iter().any(|n| n.contains("opened; input from ViceHook")) && menu.notes.iter().any(|n| n == "menu: Down by Pad"), "{:?}", menu.notes);
        drop(hook);
        assert_eq!(state() & 0x100, 0);
    }

    /// What was drawn, as parts of an SVG picture.
    static PAPER: Mutex<Vec<String>> = Mutex::new(vec![]);
    static PLAIN: Mutex<usize> = Mutex::new(0);

    fn rgba(r: f32, g: f32, b: f32, a: f32) -> String {
        format!("rgba({:.0},{:.0},{:.0},{a:.2})", r * 255.0, g * 255.0, b * 255.0)
    }
    fn written(t: crate::vise::Str) -> String {
        String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(t.data, t.len) }).replace('&', "&amp;").replace('<', "&lt;")
    }
    extern "C" fn rect(_: *mut std::ffi::c_void, x: f32, y: f32, w: f32, h: f32, r: f32, g: f32, b: f32, a: f32, round: f32) {
        lock(&PAPER).push(format!(r#"<rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="{round:.1}" fill="{}"/>"#, rgba(r, g, b, a)));
    }
    extern "C" fn outline(_: *mut std::ffi::c_void, x: f32, y: f32, w: f32, h: f32, r: f32, g: f32, b: f32, a: f32, round: f32, thick: f32) {
        lock(&PAPER).push(format!(r#"<rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="{round:.1}" fill="none" stroke="{}" stroke-width="{thick:.1}"/>"#, rgba(r, g, b, a)));
    }
    extern "C" fn line(_: *mut std::ffi::c_void, x: f32, y: f32, to_x: f32, to_y: f32, r: f32, g: f32, b: f32, a: f32, thick: f32) {
        lock(&PAPER).push(format!(r#"<line x1="{x:.1}" y1="{y:.1}" x2="{to_x:.1}" y2="{to_y:.1}" stroke="{}" stroke-width="{thick:.1}"/>"#, rgba(r, g, b, a)));
    }
    extern "C" fn gradient(_: *mut std::ffi::c_void, x: f32, y: f32, w: f32, h: f32, r: f32, g: f32, b: f32, a: f32, r1: f32, g1: f32, b1: f32, a1: f32, _: i32) {
        let mut paper = lock(&PAPER);
        let id = paper.len();
        paper.push(format!(r#"<linearGradient id="g{id}"><stop offset="0" stop-color="{}"/><stop offset="1" stop-color="{}"/></linearGradient><rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" fill="url(#g{id})"/>"#, rgba(r, g, b, a), rgba(r1, g1, b1, a1)));
    }
    extern "C" fn sized(_: *mut std::ffi::c_void, x: f32, y: f32, t: crate::vise::Str, size: f32, weight: i32, r: f32, g: f32, b: f32, a: f32, align: i32) {
        let (anchor, weight) = (["start", "middle", "end"][align as usize], [400, 600, 700][weight as usize]);
        lock(&PAPER).push(format!(r#"<text x="{x:.1}" y="{:.1}" font-size="{size:.1}" font-weight="{weight}" text-anchor="{anchor}" fill="{}">{}</text>"#, y + size * 0.82, rgba(r, g, b, a), written(t)));
    }
    extern "C" fn plain(_: *mut std::ffi::c_void, _: f32, _: f32, _: crate::vise::Str, _: f32, _: f32, _: f32, _: f32, _: f32, _: i32) {
        *lock(&PLAIN) += 1;
    }

    /// With VICE_LIGHTS_MENU set to a folder, the pictures of the menu are written there, to look at them.
    #[test]
    fn the_menu_is_drawn_with_what_the_loader_can() {
        let mut paper = std::mem::MaybeUninit::<Draw>::zeroed();
        let d = unsafe {
            let d = paper.as_mut_ptr();
            (&raw mut (*d).size).write(size_of::<Draw>() as u32);
            (&raw mut (*d).width).write(1920.0);
            (&raw mut (*d).height).write(1080.0);
            (&raw mut (*d).rect).write(rect);
            (&raw mut (*d).outline).write(outline);
            (&raw mut (*d).line).write(line);
            (&raw mut (*d).text).write(plain);
            (&raw mut (*d).text_px).write(sized);
            (&raw mut (*d).rect_gradient).write(gradient);
            &mut *d
        };
        let mut data = vice_lights_engine::config::defaults();
        let mut menu = Menu::default();
        menu.now = "police".into();
        let folder = std::env::var_os("VICE_LIGHTS_MENU").map(std::path::PathBuf::from);
        for (name, language) in [("readme", "en"), ("readme-de", "de")] {
            data["language"] = language.into(); // the first page in both languages, for tools/showcase/screens.py
            lock(&PAPER).clear();
            draw(d, &menu.view(&data));
            if let Some(folder) = &folder {
                let svg = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1920 1080" font-family="Chakra Petch, Bahnschrift, Segoe UI, sans-serif"><rect width="1920" height="1080" fill="#5b6a70"/>{}</svg>"##, lock(&PAPER).join("\n"));
                std::fs::write(folder.join(format!("menu-{name}.svg")), svg).unwrap();
            }
        }
        for (name, language, presses) in [("lights", "de", vec![Press::Down, Press::Down, Press::Down, Press::Down]), ("you", "en", vec![Press::Next, Press::Down, Press::Right, Press::Right, Press::Enter]), ("about", "de", vec![Press::Before, Press::Before, Press::Before, Press::Down])] {
            data["language"] = language.into();
            presses.into_iter().for_each(|p| drop(menu.act(p, &data)));
            lock(&PAPER).clear();
            // the first with a PlayStation controller, the second with the keyboard, the third with the mouse
            (menu.by_pad, menu.playstation, menu.by_mouse) = (name == "lights", true, name == "about");
            draw(d, &menu.view(&data));
            let drawn = lock(&PAPER).join("\n");
            assert!(drawn.contains("<line") && drawn.contains(">VICE LIGHTS<") && drawn.contains("linearGradient") && *lock(&PLAIN) == 0);
            if let Some(folder) = &folder {
                let svg = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1920 1080" font-family="Chakra Petch, Bahnschrift, Segoe UI, sans-serif"><rect width="1920" height="1080" fill="#5b6a70"/>{drawn}</svg>"##);
                std::fs::write(folder.join(format!("menu-{name}.svg")), svg).unwrap();
            }
        }
        let drawn = lock(&PAPER).join("\n");
        assert!(drawn.contains(">ENDE<") || drawn.contains(">END<"), "the key of the menu is shown");
        // The settings: one more line down. Enter asks for them, not for a measurement, and closes the menu
        (menu.open, menu.address) = (true, "127.0.0.1:47823".into());
        menu.act(Press::Down, &data);
        lock(&PAPER).clear();
        draw(d, &menu.view(&data));
        let drawn = lock(&PAPER).join("\n");
        assert!(drawn.contains(">Einstellungen öffnen<") && drawn.matches(">127.0.0.1:47823<").count() == 2, "{drawn}");
        if let Some(folder) = &folder {
            std::fs::write(folder.join("menu-settings.svg"), format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1920 1080" font-family="Chakra Petch, Bahnschrift, Segoe UI, sans-serif"><rect width="1920" height="1080" fill="#5b6a70"/>{drawn}</svg>"##)).unwrap();
        }
        assert_eq!((menu.act(Press::Enter, &data), std::mem::take(&mut menu.open_settings), menu.measure, menu.open), (None, true, false, false));
        // The Debug page: the calls with their times, and both pictures
        menu.open = true;
        menu.act(Press::Next, &data);
        assert!(menu.debugging() && menu.line == 0);
        let times = bench::Shown { calls: vec![("PLAYER::PLAYER_PED_ID", 21.5, 19.25, 27.0), ("CLOCK::GET_CLOCK_HOURS", 0.01, 0.01, 0.02)], chart: (0..120).map(|i| 17.0 + (i % 9) as f32).collect(), frames: (0..120).map(|i| if i % 37 == 0 { 48.0 } else { 33.3 }).collect(), plugins: vec![("HudMeters.asi".into(), 0.42, 3.1), ("LeonidaNativeMap.asi".into(), 2.8, 19.5)], part: Some((2, 14)), result: vec![] };
        lock(&PAPER).clear();
        draw(d, &View { debug: Some(times.clone()), ..menu.view(&data) });
        let drawn = lock(&PAPER).join("\n");
        assert!(drawn.contains(">PLAYER_PED_ID<") && drawn.contains("Ø 19.25") && drawn.contains(">DEBUG<") && drawn.contains("Teil 2/3") && drawn.contains(">LeonidaNativeMap.asi<") && !drawn.contains("PLAYS ON"), "{drawn}");
        if let Some(folder) = &folder {
            let svg = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1920 1080" font-family="Chakra Petch, Bahnschrift, Segoe UI, sans-serif"><rect width="1920" height="1080" fill="#5b6a70"/>{drawn}</svg>"##);
            std::fs::write(folder.join("menu-debug.svg"), svg).unwrap();
        }
        assert_eq!((menu.act(Press::Enter, &data), std::mem::take(&mut menu.measure)), (None, true));
        // An older loader: no sizes and no gradients, and nothing of them is called
        // ViceHook's table ends before the gradient. No line and no outline there, and nothing across the screen
        d.size = std::mem::offset_of!(Draw, rect_gradient) as u32;
        for (name, pad, playstation, mouse) in [("keys", false, false, false), ("playstation", true, true, false), ("xbox", true, false, false), ("mouse", false, false, true)] {
            (menu.by_pad, menu.playstation, menu.by_mouse) = (pad, playstation, mouse);
            lock(&PAPER).clear();
            draw(d, &menu.view(&data));
            let drawn = lock(&PAPER).join("\n");
            assert!(!drawn.contains("<line") && !drawn.contains("stroke") && !drawn.contains("NaN") && drawn.contains(">VICE LIGHTS<"), "{name}");
            if let Some(folder) = &folder {
                let svg = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1920 1080" font-family="Segoe UI, sans-serif"><rect width="1920" height="1080" fill="#5b6a70"/>{}</svg>"##, drawn.replace(" rx=", " data-rx="));
                std::fs::write(folder.join(format!("vicehook-{name}.svg")), svg).unwrap();
            }
        }
        d.size = std::mem::offset_of!(Draw, text_px) as u32;
        lock(&PAPER).clear();
        draw(d, &menu.view(&data));
        assert!(*lock(&PLAIN) > 20 && !lock(&PAPER).join("").contains("linearGradient") && !lock(&PAPER).join("").contains("<text"));
    }
}
