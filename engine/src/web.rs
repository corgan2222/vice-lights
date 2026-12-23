//! The settings page: a small web server on this computer only. Every change needs the page's own key, so
//! that no other web page can reach it. The settings program serves it, and the plugin while the game runs.
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};

use crate::config::{self, Store, change};
use crate::ha::{self, Account, encode};
use crate::room::{self, Bridge};
use crate::run::{Command, Engine, Names};
use crate::win::Claim;
use crate::{hue, lock, openrgb, screen};

const PAGE: &str = include_str!("index.html");
const LARGEST: usize = 1 << 20;
/// In the game a test ends by itself when its page has not asked for so long: it was closed, or is hidden.
const FORGOTTEN: Duration = Duration::from_secs(15);
/// What only the settings program does, see `Program`.
const ITS_OWN: [&str; 5] = ["install", "uninstall", "add_folder", "openrgb_pick", "openrgb_download"];

/// What the settings program can do and the plugin in the game cannot: put the plugin into a runner, show
/// Windows' own file dialog, download.
pub trait Program: Send + Sync {
    /// Looks for the game's runners. The .ini files of the plugins in them.
    fn look(&self, data: &Value) -> Vec<PathBuf>;
    /// The runners found, for the page.
    fn runners(&self) -> Vec<Value>;
    /// One of `ITS_OWN`.
    fn act(&self, name: &str, body: &Value, store: &Store) -> Result<(), String>;
}

pub struct Page {
    pub store: Arc<Store>,
    pub account: Arc<Account>,
    pub engine: Arc<Engine>,
    key: String,
    port: u16,
    /// None in the game.
    program: Option<Box<dyn Program>>,
    lights: Mutex<Result<Vec<Value>, String>>,
    guess: Mutex<String>,
    /// How far Home Assistant is ready for the game's values, see `Account::integration`; "" while that is not known.
    integration: Mutex<&'static str>,
    /// When the page last asked, and whether it plays something.
    asked: Mutex<(Instant, bool)>,
    stopped: AtomicBool,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

pub fn secret() -> String {
    let mut bytes = [0u8; 24];
    assert!(unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.is_ok());
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The settings program's port of the last time, a usual one, or any that is free. In the game others, always
/// the same: both pages may be open.
fn listen(store: &Store, in_game: bool) -> std::io::Result<TcpListener> {
    let last = if in_game { 0 } else { store.get()["port"].as_u64().unwrap_or(0) as u16 };
    let usual = if in_game { 47823..47833 } else { 47813..47823 };
    let ports = [last].into_iter().filter(|p| *p > 0).chain(usual).chain([0]);
    let mut result = Err(std::io::ErrorKind::AddrInUse.into());
    for port in ports {
        result = TcpListener::bind(("127.0.0.1", port)); // in use, or reserved by Windows: the next one
        if result.is_ok() {
            break;
        }
    }
    result
}

impl Page {
    pub fn serve(store: Arc<Store>, account: Arc<Account>, engine: Arc<Engine>, program: Option<Box<dyn Program>>) -> std::io::Result<Arc<Self>> {
        let listener = listen(&store, program.is_none())?;
        let port = listener.local_addr()?.port();
        let page = Arc::new(Self {
            store, account, engine, key: secret(), port, program, lights: Mutex::new(Ok(vec![])), guess: Mutex::default(), integration: Mutex::default(), asked: Mutex::new((Instant::now(), false)),
            stopped: AtomicBool::new(false), threads: Mutex::default(),
        });
        page.look_for_runners();
        if page.program.is_some() {
            let _ = page.store.update(&json!({"port": port, "exe": std::env::current_exe().unwrap_or_default()}));
        }
        page.spawn(Self::load_lights); // the names of the chosen lights, without holding up the start
        page.spawn(move |page| {
            for stream in listener.incoming().flatten() {
                if page.stopped.load(Ordering::SeqCst) {
                    return;
                }
                page.spawn(move |page| page.answer(stream));
            }
        });
        Ok(page)
    }

    /// Runs something beside the rest, until `stop` at the latest.
    fn spawn(self: &Arc<Self>, work: impl FnOnce(&Arc<Self>) + Send + 'static) {
        let mut threads = lock(&self.threads);
        if !self.stopped.load(Ordering::SeqCst) {
            threads.retain(|thread| !thread.is_finished());
            let page = self.clone();
            threads.push(std::thread::spawn(move || work(&page)));
        }
    }

    /// Ends the page and waits until none of its threads is left. The port is free then.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(("127.0.0.1", self.port)); // wakes the one that waits for a connection
        let threads = std::mem::take(&mut *lock(&self.threads));
        threads.into_iter().for_each(|thread| drop(thread.join()));
    }

    /// Ends a test the page has forgotten, so that the game gets its lights back. To be called now and then.
    pub fn tidy(&self) {
        let mut asked = lock(&self.asked);
        if asked.1 && asked.0.elapsed() > FORGOTTEN {
            asked.1 = false;
            self.engine.tell(Command::Test(String::new()));
        }
    }

    pub fn origin(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn look_for_runners(&self) {
        if let Some(program) = &self.program {
            self.store.set_inis(program.look(&self.store.get()));
        }
    }

    fn load_lights(self: &Arc<Self>) {
        let bridge = self.bridge();
        let lights = if bridge.ready() { bridge.lights() } else { Ok(vec![]) };
        *lock(&self.lights) = lights;
        self.look_for_integration();
    }

    fn look_for_integration(&self) {
        *lock(&self.integration) = if self.account.signed_in() { self.account.integration().unwrap_or_default() } else { "" };
    }

    /// The user's answer whether the game's values go to Home Assistant: "on", "off" or "hidden".
    fn share(&self, answer: &str) -> Result<(), String> {
        if answer == "on" {
            self.look_for_integration();
            if *lock(&self.integration) == "empty" {
                self.account.set_up_integration()?;
                self.look_for_integration();
            }
            match *lock(&self.integration) {
                "ready" => {}
                "old" => return Err(ha::TOO_OLD.into()),
                "missing" => return Err("PS Export Bridge is not installed in your Home Assistant.".into()),
                _ => return Err("Home Assistant did not answer. Try again.".into()),
            }
        }
        self.store.update(&json!({"ha": {"values": if ["on", "off", "hidden"].contains(&answer) { answer } else { "" }}}))
    }

    /// iCUE counts the lights of Corsair's controllers, OpenRGB cannot. What iCUE said is kept for it.
    fn note_counts(&self, data: &Value, devices: &Value) {
        let icue = devices.as_array().into_iter().flatten().filter(|d| d["via"] == "iCUE");
        let seen: serde_json::Map<String, Value> = icue.filter_map(|d| Some((d["id"].as_str()?.to_string(), d["leds"].clone()))).collect();
        let known = &data["devices"]["counts"];
        if seen.iter().any(|(id, leds)| known[id] != *leds) {
            let mut all = known.as_object().cloned().unwrap_or_default();
            all.extend(seen);
            let _ = self.store.update(&change(&["devices", "counts"], all));
        }
    }

    /// The way to the room the user chose.
    fn bridge(&self) -> Arc<dyn Bridge> {
        room::chosen(&self.store, &self.account)
    }

    fn state(&self) -> Value {
        let data = self.store.get();
        let report = self.engine.report();
        self.note_counts(&data, &report["devices"]["controlled"]);
        let mut shown = (*data).clone();
        shown["ha"] = json!({"url": data["ha"]["url"], "signed_in": self.account.signed_in(), "by_token": data["ha"]["token"] != "", "values": data["ha"]["values"], "integration": *lock(&self.integration)});
        shown["hue"] = json!({"name": data["hue"]["name"], "ip": data["hue"]["ip"], "connected": data["hue"]["key"] != ""});
        let bridge = self.bridge();
        shown["room_source"] = room::source(&data).into();
        let (lights, error) = lock(&self.lights).clone().map_or_else(|e| (vec![], e), |l| (l, String::new()));
        // Lights of the other way keep their place in the settings, but the page is about this one
        let ours = |list: &Value| list.as_array().into_iter().flatten().filter(|l| l.as_str().or(l[0].as_str()).is_some_and(|l| l.starts_with(bridge.prefix()))).cloned().collect::<Vec<_>>();
        for part in ["lights", "positions"] {
            shown[part] = ours(&data[part]).into();
        }
        for place in config::PLACES {
            shown["roles"][place] = ours(&data["roles"][place]).into();
        }
        // Only the chosen lights are passed on; the full list is read for the picker alone.
        let chosen: Vec<&Value> = lights.iter().filter(|l| data["lights"].as_array().is_some_and(|c| c.contains(&l["id"]))).collect();
        json!({
            "version": env!("CARGO_PKG_VERSION"), "in_game": self.program.is_none(), "config": shown, "runners": self.program.as_ref().map(|p| p.runners()).unwrap_or_default(),
            "devices": report["devices"], "status": report["status"], "tour": report["tour"], "lights": chosen, "lights_error": error, "room_ready": bridge.ready(),
            "guess": *lock(&self.guess), "screens": screen::screens(),
            // what the menu's Debug page measured in the game
            "bench": std::fs::read_to_string(self.store.folder.join("bench.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).unwrap_or(json!([])),
        })
    }

    /// The page only knows the lights of the way in use. Those of the other one are added again before saving.
    fn keep_other_lights(&self, changes: &mut Value) {
        let (data, prefix) = (self.store.get(), self.bridge().prefix());
        let add = |list: &mut Value, old: &Value| {
            if let Some(list) = list.as_array_mut() {
                let others = old.as_array().into_iter().flatten().filter(|l| l.as_str().or(l[0].as_str()).is_some_and(|l| !l.starts_with(prefix)));
                list.extend(others.cloned());
            }
        };
        for part in ["lights", "positions"] {
            if let Some(list) = changes.get_mut(part) {
                add(list, &data[part]);
            }
        }
        for place in config::PLACES {
            if let Some(list) = changes.get_mut("roles").and_then(|r| r.get_mut(place)) {
                add(list, &data["roles"][place]);
            }
        }
    }

    /// Signs out only after the lamps are back: without the sign-in nobody can do that any more.
    fn with_lights_back(&self, sign_out: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        self.engine.leave();
        let done = sign_out();
        self.engine.again();
        done
    }

    /// Every action of the page.
    fn act(self: &Arc<Self>, name: &str, body: &Value) -> Result<Value, String> {
        let text = |key: &str| body[key].as_str().unwrap_or_default();
        // The plugin itself has the lights in the game; the settings program has not then
        let game = self.program.is_some() && Claim::held(&Names::default().game);
        match name {
            "config" => {
                let open = ["language", "menu_key", "menu_pad", "menu", "lights", "roles", "positions", "devices", "effects", "tools"];
                let changes: serde_json::Map<String, Value> = body.as_object().into_iter().flatten().filter(|(k, _)| open.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
                let mut changes = Value::from(changes);
                self.keep_other_lights(&mut changes);
                self.store.update(&changes)?;
            }
            // Which way to the room is used: always one
            "room_source" => {
                self.store.update(&json!({"room_source": if text("way") == "hue" { "hue" } else { "ha" }}))?;
                self.load_lights();
            }
            "hue_find" => return Ok(json!({"bridges": hue::discover()})),
            "hue_pair" => {
                let done = hue::pair(&self.store, text("ip"))?;
                if !done {
                    return Ok(json!({"waiting": true}));
                }
                self.load_lights();
            }
            "hue_forget" => {
                self.with_lights_back(|| hue::forget(&self.store))?;
                self.load_lights();
            }
            name if ITS_OWN.contains(&name) => {
                let program = self.program.as_ref().ok_or("Only the program ViceLights.exe can do this.")?;
                let done = program.act(name, body, &self.store);
                self.look_for_runners();
                done?;
                self.store.update(&json!({}))?; // a new copy's .ini gets the settings
            }
            // Not "": then it would be looked for and found again
            "openrgb_forget" => self.store.update(&json!({"openrgb_exe": openrgb::NOT_WANTED}))?,
            "openrgb_search" => {
                self.store.update(&json!({"openrgb_exe": ""}))?;
                if !game {
                    self.engine.tell(Command::Scan);
                }
            }
            "tour" | "try" | "test" | "device" | "dark" | "scan" if game => return Err("The game is running and has the lights. Close it first.".into()),
            "scan" => {
                self.look_for_runners();
                self.engine.tell(Command::Scan);
            }
            "tour" => self.play(Command::Tour(body["on"] != false)),
            "try" => self.play(Command::Try(text("kind").into())),
            "test" => self.play(Command::Test(text("effect").into())),
            "device" => self.play(Command::Device(text("id").into())),
            "dark" => self.play(Command::Dark(body["on"] == true)),
            "ha_find" => *lock(&self.guess) = ha::discover().into(),
            "ha_begin" => return Ok(json!({"go": self.account.begin(text("url"), &self.origin(), secret())?})),
            "ha_token" => {
                self.account.use_token(text("url"), text("token"))?;
                self.store.update(&json!({"room_source": "ha"}))?;
                self.load_lights();
            }
            "ha_sign_out" => {
                self.with_lights_back(|| self.account.sign_out())?;
                self.load_lights();
            }
            "ha_look" => self.look_for_integration(),
            "ha_values" => self.share(text("answer"))?,
            "lights" => {
                self.load_lights();
                let mut state = self.state();
                state["all_lights"] = lock(&self.lights).clone().unwrap_or_default().into();
                return Ok(state);
            }
            "blink" => {
                let light = text("light").to_string();
                if !lock(&self.lights).as_ref().is_ok_and(|l| l.iter().any(|l| l["id"] == light.as_str())) {
                    return Err("Unknown light.".into());
                }
                let bridge = self.bridge();
                self.spawn(move |_| drop(bridge.blink(&light)));
            }
            _ => return Err("Unknown action.".into()),
        }
        if ["tour", "try", "test", "device", "dark", "scan", "openrgb_search"].contains(&name) {
            std::thread::sleep(Duration::from_millis(250)); // so that the answer shows it already
        }
        Ok(self.state())
    }

    /// Something without the game. In it, it ends when the page is not looked at any more: see `tidy`.
    fn play(&self, command: Command) {
        let starts = match &command {
            Command::Tour(on) | Command::Dark(on) => *on,
            Command::Device(id) => !id.is_empty() || self.engine.report()["status"]["dark"] == true, // dark again after it
            Command::Try(name) | Command::Test(name) => !name.is_empty(),
            _ => false,
        };
        lock(&self.asked).1 = starts && self.program.is_none();
        self.engine.tell(command);
    }

    /// Something else was started since, as from the menu in the game: that is not this page's to end.
    pub fn let_play(&self) {
        lock(&self.asked).1 = false;
    }

    fn answer(self: &Arc<Self>, stream: TcpStream) {
        // A browser also opens connections that it has no question for yet: they must not hold up `stop`
        let _ = stream.set_read_timeout(Some(Duration::from_millis(100)));
        let since = Instant::now();
        while let Err(why) = stream.peek(&mut [0]) {
            // Anything else than "nothing yet" stays so, and comes back at once: the connection is gone
            let nothing_yet = matches!(why.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted);
            if !nothing_yet || self.stopped.load(Ordering::SeqCst) || since.elapsed() > Duration::from_secs(10) {
                return;
            }
        }
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let Some(request) = Request::read(&stream) else { return };
        let (code, kind, extra, body) = self.reply(&request);
        let head = format!("HTTP/1.1 {code}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n{extra}\r\n", body.len());
        let _ = (&stream).write_all(&[head.as_bytes(), body.as_bytes()].concat());
    }

    fn reply(self: &Arc<Self>, r: &Request) -> (&'static str, &'static str, String, String) {
        const JSON: &str = "application/json";
        let error = |code, text: &str| (code, JSON, String::new(), json!({"error": text}).to_string());
        // Only this computer's own address: a web page elsewhere cannot make the browser pass this.
        if ![format!("127.0.0.1:{}", self.port), format!("localhost:{}", self.port)].contains(&r.host) {
            return error("403 Forbidden", "Not this computer.");
        }
        let (path, query) = r.path.split_once('?').unwrap_or((&r.path, ""));
        let keyed = r.key == self.key;
        if keyed {
            lock(&self.asked).0 = Instant::now();
        }
        match (r.method.as_str(), path) {
            ("GET", "/") => {
                let safe = "Content-Security-Policy: default-src 'self' 'unsafe-inline'; img-src 'self' data:; frame-ancestors 'none'\r\n";
                ("200 OK", "text/html; charset=utf-8", safe.into(), PAGE.replace("__KEY__", &self.key))
            }
            ("GET", "/ha/callback") => {
                let value = |name: &str| query.split('&').find_map(|p| p.strip_prefix(name)?.strip_prefix('=')).map(decode).unwrap_or_default();
                let place = match self.account.finish(&value("code"), &value("state")) {
                    Ok(()) => {
                        self.load_lights();
                        "/#room".to_string()
                    }
                    Err(why) => format!("/?problem={}#room", encode(&why)),
                };
                ("303 See Other", "text/plain", format!("Location: {place}\r\n"), String::new())
            }
            ("GET", "/api/state") if keyed => ("200 OK", JSON, String::new(), self.state().to_string()),
            ("POST", path) if keyed && path.starts_with("/api/") => match self.act(&path[5..], &r.body) {
                Ok(answer) => ("200 OK", JSON, String::new(), answer.to_string()),
                Err(why) => error("400 Bad Request", &why),
            },
            ("POST", _) => error("403 Forbidden", "Open the settings page again."),
            _ => error("404 Not Found", "Not found."),
        }
    }
}

fn decode(text: &str) -> String {
    let (bytes, mut out, mut i) = (text.as_bytes(), vec![], 0);
    while i < bytes.len() {
        let hex = (bytes[i] == b'%').then(|| text.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(hex.unwrap_or(if bytes[i] == b'+' { b' ' } else { bytes[i] }));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into()
}

#[derive(Default)]
struct Request {
    method: String,
    path: String,
    host: String,
    key: String,
    body: Value,
}

impl Request {
    fn read(stream: &TcpStream) -> Option<Self> {
        let mut reader = BufReader::new(stream.take(LARGEST as u64 + (64 << 10)));
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        let mut first = line.split_whitespace();
        let mut r = Self { method: first.next()?.into(), path: first.next()?.into(), ..Self::default() };
        let mut size = 0;
        loop {
            line.clear();
            reader.read_line(&mut line).ok()?;
            let Some((name, value)) = line.trim_end().split_once(':') else { break };
            let value = value.trim();
            match name.to_lowercase().as_str() {
                "host" => r.host = value.into(),
                "x-vice-lights-key" => r.key = value.into(),
                "content-length" => size = value.parse().ok().filter(|n| *n <= LARGEST)?,
                _ => {}
            }
        }
        let mut body = vec![0; size];
        reader.read_exact(&mut body).ok()?;
        r.body = serde_json::from_slice(&body).unwrap_or(json!({}));
        Some(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::Options;

    /// A settings program without a runner: those on this computer must not be touched by a test.
    struct Alone;
    impl Program for Alone {
        fn look(&self, _: &Value) -> Vec<PathBuf> {
            vec![]
        }
        fn runners(&self) -> Vec<Value> {
            vec![]
        }
        fn act(&self, _: &str, _: &Value, _: &Store) -> Result<(), String> {
            Err("Unknown folder.".into())
        }
    }

    /// A page with a settings folder and an engine of its own.
    fn page(name: &str, plugin: bool) -> Arc<Page> {
        let name = format!("{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(format!("vice-lights-{name}"));
        let _ = std::fs::remove_dir_all(&folder);
        let store = Arc::new(Store::open(folder, vec![]));
        let account = Arc::new(Account::new(store.clone()));
        let names = Names { lights: format!("Local\\ViceLights-{name}"), game: format!("Local\\ViceLights-game-{name}") };
        let engine = Engine::start(store.clone(), account.clone(), Options { game: Box::new(|| None), plugin, pc_lights: false, names });
        Page::serve(store, account, Arc::new(engine), (!plugin).then(|| Box::new(Alone) as Box<dyn Program>)).unwrap()
    }

    fn ask(page: &Page, request: &str) -> (u16, String) {
        let mut s = TcpStream::connect(("127.0.0.1", page.port)).unwrap();
        s.write_all(request.as_bytes()).unwrap();
        let mut text = String::new();
        s.read_to_string(&mut text).unwrap();
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        (head[9..12].parse().unwrap(), body.to_string())
    }

    #[test]
    fn only_this_page_may_change_anything() {
        let page = page("page", false);
        let (store, folder, port) = (page.store.clone(), page.store.folder.clone(), page.port);
        let post = |host: &str, key: &str, name: &str, body: &str| {
            ask(&page, &format!("POST /api/{name} HTTP/1.1\r\nHost: {host}\r\nX-Vice-Lights-Key: {key}\r\nContent-Length: {}\r\n\r\n{body}", body.len()))
        };
        let (here, off) = (format!("127.0.0.1:{port}"), r#"{"effects": {"enabled": false}}"#);
        assert_eq!(post(&here, "", "config", off).0, 403);
        assert_eq!(post("evil.example", &page.key, "config", off).0, 403);
        assert_eq!(ask(&page, &format!("GET /api/state HTTP/1.1\r\nHost: {here}\r\n\r\n")).0, 404);
        assert_eq!(store.get()["effects"]["enabled"], true);
        let (code, html) = ask(&page, &format!("GET / HTTP/1.1\r\nHost: {here}\r\n\r\n"));
        assert!(code == 200 && html.contains(&page.key));
        // What the page may not set: the port, the program's place, the sign-in
        let (code, state) = post(&here, &page.key, "config", r#"{"effects": {"calm": true}, "port": 1, "exe": "c:\\evil.exe", "openrgb_exe": "c:\\evil.exe", "ha": {"token": "x"}}"#);
        let state: Value = serde_json::from_str(&state).unwrap();
        assert_eq!((code, &state["config"]["effects"]["calm"], &state["config"]["ha"]["signed_in"]), (200, &json!(true), &json!(false)));
        assert!(state["config"]["ha"].get("token").is_none() && store.get()["port"] == port && !store.get()["exe"].as_str().unwrap().contains("evil"));
        assert_eq!(store.get()["openrgb_exe"], "");
        // Lights of the way that is not in use stay, and the page does not see them
        store.update(&json!({"lights": ["hue:a", "light.b"], "roles": {"sky": ["hue:a"], "left": ["light.b"]}, "positions": [["hue:a", 0.5, 0.1]]})).unwrap();
        let (_, state) = post(&here, &page.key, "config", r#"{"lights": ["light.b", "light.c"], "roles": {"sky": ["light.c"], "left": []}, "positions": []}"#);
        let state: Value = serde_json::from_str(&state).unwrap();
        assert_eq!((&state["config"]["lights"], &state["config"]["roles"]["sky"]), (&json!(["light.b", "light.c"]), &json!(["light.c"])));
        let kept = store.get();
        assert_eq!((&kept["lights"], &kept["roles"]["sky"], &kept["positions"]), (&json!(["hue:a", "light.b", "light.c"]), &json!(["light.c", "hue:a"]), &json!([["hue:a", 0.5, 0.1]])));
        assert_eq!(post(&here, &page.key, "hue_pair", r#"{"ip": "8.8.8.8"}"#).0, 400); // never outside the home
        assert_eq!(post(&here, &page.key, "install", r#"{"folder": "c:\\windows"}"#).0, 400);
        let (code, _) = ask(&page, &format!("GET /ha/callback?code=good&state=forged HTTP/1.1\r\nHost: {here}\r\n\r\n"));
        assert_eq!((code, decode("a%20b%2Bc+d%")), (303, "a b+c d%".into()));
        page.stop();
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_connection_that_was_reset_is_left_at_once() {
        let page = page("page-reset", true);
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let browser = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (stream, _) = listener.accept().unwrap();
        (&stream).write_all(b"x").unwrap();
        std::thread::sleep(Duration::from_millis(50));
        drop(browser); // with something unread: Windows resets the connection
        std::thread::sleep(Duration::from_millis(50));
        let since = Instant::now();
        page.answer(stream);
        assert!(since.elapsed() < Duration::from_secs(1), "{:?}", since.elapsed());
        page.stop();
        page.engine.stop();
        let _ = std::fs::remove_dir_all(&page.store.folder);
    }

    #[test]
    fn in_the_game_it_plays_tests_and_leaves_nothing_behind() {
        let page = page("page-in-game", true);
        let (here, key, port) = (format!("127.0.0.1:{}", page.port), page.key.clone(), page.port);
        let post = |name: &str, body: &str| ask(&page, &format!("POST /api/{name} HTTP/1.1\r\nHost: {here}\r\nX-Vice-Lights-Key: {key}\r\nContent-Length: {}\r\n\r\n{body}", body.len()));
        for only_the_program in ITS_OWN {
            assert_eq!(post(only_the_program, "{}").0, 400);
        }
        // the settings program's own lines are not touched
        assert_eq!((&page.store.get()["port"], &page.store.get()["exe"]), (&json!(0), &json!("")));
        let until = |what: &str, wanted: bool| {
            let since = Instant::now();
            while (page.engine.report()[what] == true) != wanted {
                assert!(since.elapsed() < Duration::from_secs(5), "{what} is not {wanted}");
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        until("tour", false);
        let (code, state) = post("tour", r#"{"on": true}"#);
        assert!(code == 200 && serde_json::from_str::<Value>(&state).unwrap()["in_game"] == true);
        until("tour", true);
        page.tidy(); // the page is still there
        lock(&page.asked).0 = Instant::now().checked_sub(FORGOTTEN * 2).unwrap();
        page.tidy();
        until("tour", false);
        // A browser's idle connection does not hold up the end, and the port is free at once
        let idle = TcpStream::connect(("127.0.0.1", port)).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        let since = Instant::now();
        page.stop();
        assert!(since.elapsed() < Duration::from_secs(1), "{:?}", since.elapsed());
        assert_eq!(Arc::strong_count(&page), 1); // every thread had one of its own
        drop(idle);
        drop(TcpListener::bind(("127.0.0.1", port)).unwrap());
        page.engine.stop();
        let _ = std::fs::remove_dir_all(&page.store.folder);
    }
}
