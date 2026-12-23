//! The whole engine against a stand-in Home Assistant. Touches no real light.
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use vice_lights_core::game::Game;
use vice_lights_engine::config::Store;
use vice_lights_engine::ha::Account;
use vice_lights_engine::room::{self, Bridge};
use vice_lights_engine::lock;
use vice_lights_engine::run::{Command, Engine, Names, Options};
use vice_lights_engine::share::Share;
use vice_lights_engine::web::Page;

/// Signs in with code "good", hands out tokens, lists three lights and notes every service call.
struct FakeHa {
    url: String,
    calls: Arc<Mutex<Vec<(String, Value)>>>,
    forms: Arc<Mutex<Vec<String>>>,
    /// The integration PS Export Bridge: "missing", "old", "old, not set up", "empty", "not for this account" or "ready".
    bridge: Arc<Mutex<&'static str>>,
}

impl FakeHa {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let ha = Self { url: format!("http://{}", listener.local_addr().unwrap()), calls: Arc::default(), forms: Arc::default(), bridge: Arc::new(Mutex::new("missing")) };
        let (calls, forms, bridge) = (ha.calls.clone(), ha.forms.clone(), ha.bridge.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let (calls, forms, bridge) = (calls.clone(), forms.clone(), bridge.clone());
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let (mut first, mut size, mut token) = (String::new(), 0, String::new());
                    reader.read_line(&mut first).unwrap();
                    loop {
                        let mut line = String::new();
                        reader.read_line(&mut line).unwrap();
                        let Some((name, value)) = line.trim().split_once(": ") else { break };
                        match name.to_lowercase().as_str() {
                            "content-length" => size = value.parse().unwrap(),
                            "authorization" => token = value.to_string(),
                            _ => {}
                        }
                    }
                    let mut body = vec![0; size];
                    reader.read_exact(&mut body).unwrap();
                    let body = String::from_utf8(body).unwrap();
                    let path = first.split(' ').nth(1).unwrap_or_default();
                    let (code, answer) = if token.is_empty() { None } else { integration(&first, path, &body, &calls, &mut lock(&bridge)) }.unwrap_or_else(|| reply(path, &token, &body, &calls, &forms));
                    let _ = write!(stream, "HTTP/1.1 {code} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len());
                });
            }
        });
        ha
    }

    fn count(&self, name: &str) -> usize {
        lock(&self.calls).iter().filter(|c| c.0 == name).count()
    }
}

fn reply(path: &str, token: &str, body: &str, calls: &Mutex<Vec<(String, Value)>>, forms: &Mutex<Vec<String>>) -> (u16, String) {
    if path == "/auth/providers" {
        return (200, json!({"providers": []}).to_string());
    }
    if path == "/auth/token" {
        lock(forms).push(body.into());
        return match body {
            b if b.contains("code=good") => (200, json!({"access_token": "access-1", "refresh_token": "refresh-1", "expires_in": 1800}).to_string()),
            b if b.contains("refresh_token=refresh-1") => (200, json!({"access_token": "access-2", "expires_in": 1800}).to_string()),
            b if b.contains("action=revoke") => (200, String::new()),
            _ => (400, "{}".into()),
        };
    }
    if !["Bearer access-1", "Bearer access-2", "Bearer long-lived"].contains(&token) {
        return (401, "{}".into());
    }
    if path == "/api/states" {
        let light = |id: &str, state: &str, a: Value| json!({"entity_id": id, "state": state, "attributes": a});
        return (200, json!([
            light("light.go_left", "on", json!({"friendly_name": "Hue Go", "supported_color_modes": ["xy"], "effect_list": ["candle", "fire"]})),
            light("light.ceiling", "off", json!({"friendly_name": "Ceiling", "supported_color_modes": ["rgb"]})),
            light("light.white", "on", json!({"supported_color_modes": ["brightness"]})),
            light("light.gone", "unavailable", json!({})),
            light("switch.fan", "on", json!({})),
        ]).to_string());
    }
    if path == "/api/template" {
        return (200, "light.go_left=Office\nlight.ceiling=Office\nlight.white=\n".into());
    }
    if let Some(service) = path.strip_prefix("/api/services/") {
        lock(calls).push((service.into(), serde_json::from_str(body).unwrap()));
        return (200, "[]".into());
    }
    (200, json!({"state": "on"}).to_string())
}

/// What has to do with the integration, as Home Assistant 2026.10 answers.
fn integration(first: &str, path: &str, body: &str, calls: &Mutex<Vec<(String, Value)>>, state: &mut &'static str) -> Option<(u16, String)> {
    let flow = "/api/config/config_entries/flow";
    let there = |yes: bool| if yes { json!(["hue", "ps_export_bridge"]) } else { json!(["hue"]) };
    Some(match path {
        "/api/ps_export_bridge/game" if *state != "ready" => (404, "404: Not Found".into()),
        "/api/ps_export_bridge/game" if first.starts_with("GET") => (200, json!({"api": 1, "ready": true}).to_string()),
        "/api/ps_export_bridge/game" => {
            lock(calls).push(("game".into(), serde_json::from_str(body).unwrap()));
            (200, json!({"ok": true}).to_string())
        }
        "/api/config" => (200, json!({"components": there(*state == "old")}).to_string()),
        "/api/config/config_entries/flow_handlers" => (200, there(*state != "missing").to_string()),
        p if p == flow && *state == "not for this account" => (401, "401: Unauthorized".into()),
        p if p == flow => {
            assert_eq!(serde_json::from_str::<Value>(body).unwrap(), json!({"handler": "ps_export_bridge"}));
            (200, if *state == "empty" { json!({"type": "menu", "flow_id": "f1", "menu_options": ["ps5", "pc"]}) } else { json!({"type": "form", "flow_id": "f1"}) }.to_string())
        }
        p if p.strip_prefix(flow) == Some("/f1") => {
            lock(calls).push((first.split(' ').next().unwrap().into(), serde_json::from_str(body).unwrap_or_default()));
            if first.starts_with("POST") {
                *state = "ready";
            }
            (200, json!({"type": "create_entry"}).to_string())
        }
        _ => return None,
    })
}

struct Setup {
    ha: FakeHa,
    folder: PathBuf,
    store: Arc<Store>,
    account: Arc<Account>,
    name: &'static str,
}

impl Setup {
    fn new(name: &'static str) -> Self {
        let folder = std::env::temp_dir().join(format!("vice-lights-whole-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let store = Arc::new(Store::open(folder.clone(), vec![]));
        Self { ha: FakeHa::start(), folder, account: Arc::new(Account::new(store.clone())), store, name }
    }

    fn sign_in(&self) {
        let go = self.account.begin(&(self.ha.url.clone() + "/lovelace"), "http://127.0.0.1:1", "s3cret".into()).unwrap();
        assert!(go.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A1%2Fha%2Fcallback") && go.contains("state=s3cret"), "{go}");
        self.account.finish("good", "s3cret").unwrap();
        self.store.update(&json!({"lights": ["light.ceiling", "light.go_left"], "roles": {"sky": ["light.ceiling"], "left": ["light.go_left"], "floor": ["light.white"]}})).unwrap();
    }

    fn names(&self) -> Names {
        let name = |kind| format!("Local\\ViceLights-test-{kind}-{}-{}", std::process::id(), self.name);
        Names { lights: name("lights"), game: name("game") }
    }

    fn engine(&self, plugin: bool, game: impl Fn() -> Option<Game> + Send + 'static) -> Engine {
        Engine::start(self.store.clone(), self.account.clone(), Options { game: Box::new(game), plugin, pc_lights: false, names: self.names() })
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn wait(seconds: u64, mut done: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < end {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    false
}

fn effect(e: &Engine) -> String {
    e.report()["status"]["effect"].as_str().unwrap_or_default().into()
}

#[test]
fn lights_are_remembered_first_and_put_back_after() {
    let s = Setup::new("room");
    s.sign_in();
    let lights = s.account.lights().unwrap();
    let names: Vec<_> = lights.iter().map(|l| (l["id"].as_str().unwrap(), l["area"].as_str().unwrap(), l["color"] == true)).collect();
    assert_eq!(names, [("light.ceiling", "Office", true), ("light.go_left", "Office", true), ("light.white", "", false)]);
    assert_eq!(s.store.get()["roles"]["floor"], json!([])); // a light that was not chosen gets no place
    let engine = s.engine(false, || None);
    engine.tell(Command::Tour(true));
    assert!(wait(6, || s.ha.count("scene/create") == 2 && s.ha.count("light/turn_on") >= 2));
    let calls = lock(&s.ha.calls).clone();
    assert_eq!(calls[0].0, "scene/create"); // before they are touched
    let lit: BTreeSet<&str> = calls.iter().filter(|c| c.0 == "light/turn_on").flat_map(|c| c.1["entity_id"].as_array().unwrap()).filter_map(Value::as_str).collect();
    assert!(lit.is_subset(&BTreeSet::from(["light.ceiling", "light.go_left"]))); // never a light that has no place
    assert!(room::left_behind(&s.store));
    engine.tell(Command::Tour(false));
    assert!(wait(6, || s.ha.count("scene/turn_on") == 2 && !room::left_behind(&s.store)));
    drop(engine);
}

#[test]
fn a_run_that_ended_badly_is_put_right() {
    let s = Setup::new("recover");
    s.sign_in();
    std::fs::write(s.folder.join("room-active"), "left\nsky\nnonsense").unwrap();
    room::recover(s.store.clone());
    let scenes: Vec<Value> = lock(&s.ha.calls).iter().map(|c| c.1["entity_id"].clone()).collect();
    assert_eq!(scenes, ["scene.vice_lights_before_left", "scene.vice_lights_before_sky"]);
    assert!(!room::left_behind(&s.store));
}

#[test]
fn the_integration_is_found_and_set_up() {
    let s = Setup::new("integration");
    assert!(s.account.integration().is_err()); // not signed in
    s.sign_in();
    for (state, found) in [("missing", "missing"), ("old", "old"), ("old, not set up", "empty"), ("not for this account", "empty"), ("empty", "empty")] {
        *lock(&s.ha.bridge) = state;
        assert_eq!(s.account.integration(), Ok(found), "{state}");
    }
    *lock(&s.ha.bridge) = "old, not set up";
    assert!(s.account.set_up_integration().unwrap_err().contains("too old"));
    assert_eq!(s.ha.count("DELETE"), 1); // what was begun is taken back
    *lock(&s.ha.bridge) = "not for this account";
    assert!(s.account.set_up_integration().unwrap_err().contains("may not add"));
    *lock(&s.ha.bridge) = "empty";
    s.account.set_up_integration().unwrap();
    assert_eq!((s.account.integration(), lock(&s.ha.calls).last().unwrap()), (Ok("ready"), &("POST".to_string(), json!({"next_step_id": "pc"}))));
}

#[test]
fn the_values_go_to_home_assistant_only_after_a_yes() {
    let s = Setup::new("share");
    s.sign_in();
    *lock(&s.ha.bridge) = "ready";
    let game = Arc::new(Mutex::new(Some((Some(Game { wanted: 1, ..Game::NOON }), vec![("overall", 12.119_999)]))));
    let (g, notes) = (game.clone(), Arc::new(Mutex::new(vec![])));
    let n = notes.clone();
    let share = Share::start(s.store.clone(), s.account.clone(), Box::new(move || lock(&g).clone()), Box::new(move |text| lock(&n).push(text)));
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(s.ha.count("game"), 0);
    let say = |answer: &str| s.store.update(&json!({"ha": {"values": answer}})).unwrap();
    let last = || lock(&s.ha.calls).iter().rfind(|c| c.0 == "game").map(|c| c.1.clone()).unwrap_or_default();
    say("on");
    assert!(wait(3, || s.ha.count("game") == 1));
    assert_eq!((&last()["state"], &last()["progress"], &last()["live"]["gta6_wanted"]), (&json!("playing"), &json!({"gta6_overall": 12.12}), &json!(1)));
    assert!(last()["machine"]["size_space"].as_u64() > Some(0) && last()["machine"].get("fps").is_none(), "{}", last()); // no game draws here
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(s.ha.count("game"), 1); // nothing new
    let change = |what: fn(&mut Game)| what(lock(&game).as_mut().unwrap().0.as_mut().unwrap());
    change(|g| g.speed = 50); // on foot that says nothing
    change(|g| (g.wanted, g.paused) = (4, true));
    assert!(wait(2, || last()["live"]["gta6_wanted"] == 4 && last()["state"] == "paused"));
    change(|g| (g.wanted, g.black) = (0, true)); // a loading screen says what is not so
    std::thread::sleep(Duration::from_millis(1300));
    assert_eq!(s.ha.count("game"), 2);
    lock(&game).as_mut().unwrap().0 = None; // it loads
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(s.ha.count("game"), 2);
    say("off");
    assert!(wait(2, || last() == json!({"state": "closed"})));
    lock(&game).as_mut().unwrap().0 = Some(Game::NOON);
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(s.ha.count("game"), 3);
    say("on");
    assert!(wait(2, || last()["state"] == "playing"));
    *lock(&s.ha.bridge) = "missing"; // Home Assistant does not take it: said once, and the end does not wait
    lock(&game).as_mut().unwrap().0 = Some(Game { wanted: 5, ..Game::NOON });
    assert!(wait(3, || lock(&notes).len() == 1));
    *lock(&s.ha.bridge) = "ready";
    let before = s.ha.count("game");
    drop(share);
    assert_eq!(s.ha.count("game"), before);
    let share = Share::start(s.store.clone(), s.account.clone(), Box::new(|| Some((Some(Game::NOON), vec![]))), Box::new(|_| {}));
    assert!(wait(2, || s.ha.count("game") == before + 1));
    drop(share); // the game ends
    assert_eq!(last(), json!({"state": "closed"}));
}

/// The settings page inside the game plays its tests there, too.
#[test]
fn every_test_plays_in_the_game_which_gets_its_lights_back() {
    let s = Setup::new("in-game");
    let plugin = s.engine(true, || Some(Game { wanted: 3, ..Game::NOON }));
    let shows = |what: &str, value: Value| plugin.report()["status"][what] == value;
    assert!(wait(5, || effect(&plugin) == "police x3"));
    for (start, end, what, value) in [
        (Command::Tour(true), Command::Tour(false), "title", None),
        (Command::Try("sound".into()), Command::Try(String::new()), "trial", Some(json!("sound"))),
        (Command::Device("no such".into()), Command::Device(String::new()), "device", Some(json!("no such"))),
        (Command::Dark(true), Command::Dark(false), "dark", Some(json!(true))),
    ] {
        plugin.tell(start);
        assert!(wait(3, || effect(&plugin) != "police x3" && value.as_ref().map_or(plugin.report()["tour"] == true, |v| shows(what, v.clone()))), "{what}");
        plugin.tell(end);
        assert!(wait(3, || effect(&plugin) == "police x3" && plugin.report()["tour"] == false), "{what}");
    }
}

/// The game crashed, and the user chose the other way to the room since.
#[test]
fn the_next_game_puts_back_what_the_last_one_left_whichever_way() {
    let s = Setup::new("next-game");
    s.sign_in();
    let _bridge = paired(&s);
    s.store.update(&json!({"room_source": "hue"})).unwrap();
    std::fs::write(s.folder.join("room-active"), "left\nsky").unwrap();
    let _plugin = s.engine(true, || None);
    assert!(wait(5, || s.ha.count("scene/turn_on") == 2 && !room::left_behind(&s.store)));
}

#[test]
fn a_wrong_sign_in_is_refused_and_signing_out_forgets() {
    let s = Setup::new("sign-in");
    s.account.begin(&s.ha.url, "http://127.0.0.1:1", "right".into()).unwrap();
    assert!(s.account.finish("good", "forged").is_err() && !s.account.signed_in());
    assert!(s.account.begin("http://127.0.0.1:9", "http://127.0.0.1:1", "x".into()).is_err());
    s.sign_in();
    let again = Account::new(s.store.clone()); // as after a restart: only the refresh token is kept
    assert_eq!(again.lights().unwrap().len(), 3);
    again.sign_out().unwrap();
    assert!(lock(&s.ha.forms).iter().any(|f| f.contains("action=revoke") && f.contains("token=refresh-1")));
    assert!(!again.signed_in());
    assert!(again.use_token(&s.ha.url, "wrong").is_err());
    again.use_token(&s.ha.url, " long-lived ").unwrap();
    assert!(again.signed_in());
}

#[test]
fn follows_the_game_and_the_settings_program_steps_back() {
    let s = Setup::new("game");
    let page = s.engine(false, || None);
    assert!(wait(3, || effect(&page) == "waiting" && page.report()["devices"]["scanning"] == false));
    let game = Arc::new(Mutex::new(Some(Game { wanted: 3, ..Game::NOON })));
    let g = game.clone();
    let plugin = s.engine(true, move || *lock(&g));
    let g = game.clone();
    assert!(wait(5, || effect(&plugin) == "police x3"));
    assert!(wait(3, || effect(&page) == "police x3" && page.report()["status"]["alive"] == true)); // what the plugin reports
    let second = s.engine(true, move || *lock(&g)); // the other loader's copy
    std::thread::sleep(Duration::from_millis(300));
    assert!(second.report().is_null() && second.notes().iter().any(|n| n.contains("another copy")));
    *lock(&game) = Some(Game { paused: true, wanted: 3, ..Game::NOON });
    assert!(wait(3, || effect(&plugin) == "off" && plugin.report()["status"]["paused"] == true));
    // What is changed in the game, which has settings of its own from the same file, reaches the open program too
    Store::open(s.folder.clone(), vec![]).update(&json!({"effects": {"police": false}})).unwrap();
    assert!(wait(3, || s.store.get()["effects"]["police"] == false));
    *lock(&game) = Some(Game { wanted: 3, ..Game::NOON });
    assert!(wait(3, || effect(&plugin) == "normal"));
    drop(plugin);
    assert!(wait(5, || effect(&second) == "normal")); // takes over
    drop(second);
    assert!(wait(5, || effect(&page) == "waiting"));
}

#[test]
fn music_reaches_every_place_and_never_floods_the_bridge() {
    let s = Setup::new("music");
    s.sign_in();
    s.store.update(&json!({"roles": {"sky": [], "left": ["light.ceiling"], "right": ["light.go_left"]}})).unwrap();
    let engine = s.engine(true, || Some(Game::NOON));
    drop(engine); // only to see that an end right after the start is clean
    let engine = s.engine(false, || None);
    engine.tell(Command::Tour(true));
    // into the tour's sound scene, 25 seconds in
    assert!(wait(32, || effect(&engine) == "music"));
    let (from, start) = (lock(&s.ha.calls).len(), Instant::now());
    std::thread::sleep(Duration::from_secs(3));
    let sent: Vec<Value> = lock(&s.ha.calls)[from..].iter().filter(|c| c.0 == "light/turn_on").map(|c| c.1["entity_id"][0].clone()).collect();
    assert!(sent.len() as f64 / start.elapsed().as_secs_f64() <= 9.5, "{}", sent.len());
    assert!(["light.ceiling", "light.go_left"].iter().all(|l| sent.iter().filter(|x| x == l).count() >= 3), "{sent:?}");
}

/// A flash lasts a moment, and the bridge is busy: every lamp must get it all the same.
#[test]
fn every_hit_reaches_both_lamps() {
    let s = Setup::new("flash");
    s.sign_in();
    s.store.update(&json!({"roles": {"sky": [], "left": ["light.ceiling"], "right": ["light.go_left"]}})).unwrap();
    let page = s.engine(false, || None);
    page.tell(Command::Test("hit".into()));
    std::thread::sleep(Duration::from_millis(8300)); // three hits, the first after 1.5 s, one every 2.5 s
    let calls = lock(&s.ha.calls).clone();
    for light in ["light.ceiling", "light.go_left"] {
        let sent: Vec<&Value> = calls.iter().filter(|c| c.0 == "light/turn_on" && c.1["entity_id"][0] == light).map(|c| &c.1).collect();
        let hits = sent.iter().filter(|c| c["rgb_color"] == json!([255, 110, 0]) && c["transition"] == 0.0).count();
        assert_eq!(hits, 3, "{light}: {sent:?}");
        // and goes back quickly
        let after = sent.iter().skip_while(|c| c["transition"] != 0.0).find(|c| c["transition"] != 0.0).unwrap();
        assert!(after["transition"].as_f64().unwrap() <= 0.4);
    }
}

#[test]
fn one_effect_plays_until_it_is_stopped_and_keys_turn_switches_over() {
    let s = Setup::new("test");
    s.sign_in();
    let page = s.engine(false, || None);
    page.tell(Command::Test("hit".into()));
    let mut hits = 0;
    let mut last = String::new();
    assert!(wait(8, || {
        let now = effect(&page);
        hits += usize::from(now == "hit" && last != "hit");
        last = now;
        hits >= 3 // it repeats
    }));
    assert_eq!(page.report()["status"]["test"], "hit");
    s.store.update(&json!({"effects": {"police": false, "enabled": false}})).unwrap(); // tried even when switched off
    page.tell(Command::Test("police".into()));
    assert!(wait(3, || effect(&page) == "police x1"));
    assert!(wait(3, || s.ha.count("light/turn_on") > 0));
    s.store.update(&json!({"effects": {"room": false}})).unwrap();
    page.tell(Command::Test(String::new()));
    assert!(wait(3, || effect(&page) == "off" && page.report()["status"]["test"].is_null() && !room::left_behind(&s.store)));
    drop(page);
    // In the game: the room takes no part any more, and the menu turns the ambilight on
    s.store.update(&json!({"effects": {"enabled": true}})).unwrap();
    let plugin = s.engine(true, || Some(Game::NOON));
    assert!(wait(3, || effect(&plugin) == "normal"));
    plugin.tell(Command::Test("police".into())); // from the menu
    assert!(wait(3, || effect(&plugin) == "police x1"));
    plugin.tell(Command::Test(String::new()));
    // a test plays in the room as well, and gives it back
    assert!(wait(3, || effect(&plugin) == "normal" && !room::left_behind(&s.store)));
    let before = s.ha.count("light/turn_on");
    plugin.tell(Command::Set("ambilight", true.into()));
    assert!(wait(3, || s.store.get()["effects"]["ambilight"] == true));
    assert_eq!((effect(&plugin).as_str(), &s.store.get()["effects"]["ambilight"], s.ha.count("light/turn_on")), ("normal", &json!(true), before));
}

/// A stand-in Hue bridge: gives a key once its button is pressed, and keeps what its lights are like.
struct FakeHue {
    address: String,
    pressed: Arc<Mutex<bool>>,
    lights: Arc<Mutex<Vec<Value>>>,
    calls: Arc<Mutex<Vec<(Instant, String, Value)>>>,
}

impl FakeHue {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let light = |id: &str, name: &str, on: bool| json!({"id": id, "owner": {"rid": format!("dev-{id}")}, "metadata": {"name": name}, "on": {"on": on}, "dimming": {"brightness": 42.0},
            "color": {"xy": {"x": 0.5, "y": 0.4}}, "color_temperature": {"mirek": null, "mirek_valid": false}, "effects": {"effect_values": ["no_effect", "candle", "fire"], "status": "no_effect"}});
        let mut white = light("w", "White", true);
        white.as_object_mut().unwrap().remove("color");
        let hue = Self {
            address: listener.local_addr().unwrap().to_string(),
            pressed: Arc::default(),
            lights: Arc::new(Mutex::new(vec![light("a", "Go left", true), light("b", "Go right", false), white])),
            calls: Arc::default(),
        };
        let (pressed, lights, calls) = (hue.pressed.clone(), hue.lights.clone(), hue.calls.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (pressed, lights, calls) = (pressed.clone(), lights.clone(), calls.clone());
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    loop {
                        let (mut first, mut size, mut key) = (String::new(), 0, String::new());
                        if reader.read_line(&mut first).unwrap_or(0) == 0 {
                            return;
                        }
                        loop {
                            let mut line = String::new();
                            reader.read_line(&mut line).unwrap();
                            let Some((name, value)) = line.trim().split_once(": ") else { break };
                            match name.to_lowercase().as_str() {
                                "content-length" => size = value.parse().unwrap(),
                                "hue-application-key" => key = value.into(),
                                _ => {}
                            }
                        }
                        let mut body = vec![0; size];
                        reader.read_exact(&mut body).unwrap();
                        let body: Value = serde_json::from_slice(&body).unwrap_or_default();
                        let path = first.split(' ').nth(1).unwrap();
                        let id = path.strip_prefix("/clip/v2/resource/light/");
                        let (code, answer) = match (first.split(' ').next().unwrap(), path) {
                            ("GET", "/api/0/config") => (200, json!({"name": "My bridge", "bridgeid": "001788FFFE", "modelid": "BSB002"})),
                            ("POST", "/api") if !*lock(&pressed) => (200, json!([{"error": {"type": 101, "description": "link button not pressed"}}])),
                            ("POST", "/api") => (200, json!([{"success": {"username": "the-key"}}])),
                            _ if key != "the-key" => (403, json!({"errors": [{"description": "unauthorized"}]})),
                            ("GET", "/clip/v2/resource/light") => (200, json!({"data": *lock(&lights)})),
                            ("GET", "/clip/v2/resource/room") => (200, json!({"data": [{"metadata": {"name": "Office"}, "children": [{"rid": "dev-a"}, {"rid": "dev-b"}]}]})),
                            ("GET", _) => (200, json!({"data": lock(&lights).iter().filter(|l| Some(l["id"].as_str().unwrap()) == id).collect::<Vec<_>>()})),
                            _ => {
                                lock(&calls).push((Instant::now(), id.unwrap().into(), body.clone()));
                                let mut all = lock(&lights);
                                let light = all.iter_mut().find(|l| Some(l["id"].as_str().unwrap()) == id).unwrap();
                                for part in ["on", "dimming", "color"] {
                                    if let Some(v) = body.get(part) {
                                        light[part] = v.clone();
                                    }
                                }
                                if let Some(e) = body.get("effects") {
                                    light["effects"]["status"] = e["effect"].clone();
                                }
                                (200, json!({"data": [{"rid": id}], "errors": []}))
                            }
                        };
                        let answer = answer.to_string();
                        let _ = write!(&stream, "HTTP/1.1 {code} X\r\nContent-Length: {}\r\n\r\n{answer}", answer.len());
                    }
                });
            }
        });
        hue
    }
}

fn paired(s: &Setup) -> FakeHue {
    use vice_lights_engine::hue;
    let bridge = FakeHue::start();
    assert_eq!(hue::pair(&s.store, &bridge.address), Ok(false)); // the button first
    assert_eq!(room::source(&s.store.get()), "ha");
    *lock(&bridge.pressed) = true;
    assert_eq!(hue::pair(&s.store, &bridge.address), Ok(true));
    let data = s.store.get();
    assert_eq!((room::source(&data), data["hue"]["name"].as_str(), data["hue"]["id"].as_str()), ("hue", Some("My bridge"), Some("001788fffe")));
    let file = std::fs::read_to_string(s.folder.join("config.json")).unwrap();
    assert!(!file.contains("the-key")); // sealed
    s.store.update(&json!({"lights": ["light.ceiling", "light.go_left", "hue:a", "hue:b"], "roles": {"sky": ["light.ceiling"], "left": ["light.go_left", "hue:a"], "right": ["hue:b"]}})).unwrap();
    bridge
}

#[test]
fn a_hue_bridge_is_set_up_plays_and_gets_its_lights_back() {
    let s = Setup::new("hue");
    let bridge = paired(&s);
    let before = lock(&bridge.lights).clone();
    let lights = room::chosen(&s.store, &s.account).lights().unwrap();
    let names: Vec<_> = lights.iter().map(|l| (l["id"].as_str().unwrap(), l["area"].as_str().unwrap(), l["color"] == true)).collect();
    assert_eq!(names, [("hue:a", "Office", true), ("hue:b", "Office", true), ("hue:w", "", false)]);
    let engine = s.engine(false, || None);
    engine.tell(Command::Test("police".into()));
    assert!(wait(6, || lock(&bridge.calls).len() >= 4));
    assert!(room::left_behind(&s.store));
    let calls = lock(&bridge.calls).clone();
    assert!(calls.iter().all(|c| c.1 != "w") && calls.iter().any(|c| c.2["color"]["xy"]["x"] == 0.6401 && c.2["dimming"]["brightness"] == 100.0 && c.2["dynamics"]["duration"] == 0));
    engine.tell(Command::Test("fire".into()));
    assert!(wait(6, || lock(&bridge.lights)[0]["effects"]["status"] == "fire")); // the lamp's own
    engine.tell(Command::Test(String::new()));
    assert!(wait(8, || !room::left_behind(&s.store)));
    assert_eq!(*lock(&bridge.lights), before);
    assert!(lock(&s.ha.calls).is_empty()); // Home Assistant is left alone
    // After a crash the file says what they were like
    engine.tell(Command::Test("police".into()));
    assert!(wait(6, || lock(&bridge.lights)[1]["on"]["on"] == true));
    let (active, kept) = (std::fs::read(s.folder.join("room-active-hue")).unwrap(), std::fs::read(s.folder.join("hue-before.json")).unwrap());
    drop(engine);
    lock(&bridge.lights)[1]["on"] = json!({"on": true});
    std::fs::write(s.folder.join("room-active-hue"), active).unwrap();
    std::fs::write(s.folder.join("hue-before.json"), kept).unwrap();
    room::recover(s.store.clone());
    assert_eq!(*lock(&bridge.lights), before);
    assert!(!room::left_behind(&s.store) && !s.folder.join("hue-before.json").exists());
}

/// Whoever disconnects while the lamps play gets them back first; what an older version left behind is dropped.
#[test]
fn signing_out_gives_the_lights_back_and_leaves_nothing() {
    let s = Setup::new("sign-out");
    s.sign_in();
    let bridge = paired(&s);
    let before = lock(&bridge.lights).clone();
    let engine = Arc::new(s.engine(false, || None));
    let page = Page::serve(s.store.clone(), s.account.clone(), engine.clone(), None).unwrap();
    let host = page.origin().replace("http://", "");
    let ask = |request: String| {
        let mut c = TcpStream::connect(&host).unwrap();
        c.write_all(request.as_bytes()).unwrap();
        let mut answer = String::new();
        c.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
        answer
    };
    let html = ask(format!("GET / HTTP/1.1\r\nHost: {host}\r\n\r\n"));
    let key: String = html.split_once(r#"onst KEY = ""#).unwrap().1.chars().take_while(char::is_ascii_hexdigit).collect();
    let post = |name: &str| ask(format!("POST /api/{name} HTTP/1.1\r\nHost: {host}\r\nX-Vice-Lights-Key: {key}\r\nContent-Length: 2\r\n\r\n{{}}"));
    engine.tell(Command::Test("police".into()));
    assert!(wait(6, || lock(&bridge.calls).len() >= 4) && room::left_behind(&s.store));
    post("hue_forget");
    assert_eq!(*lock(&bridge.lights), before);
    assert!(!room::left_behind(&s.store) && !s.folder.join("hue-before.json").exists());
    assert!(wait(5, || engine.drives()), "the rest goes on");
    // The same with Home Assistant
    s.store.update(&json!({"room_source": "ha"})).unwrap();
    engine.tell(Command::Test("police".into()));
    assert!(wait(6, || s.ha.count("light/turn_on") > 1) && room::left_behind(&s.store));
    post("ha_sign_out");
    assert_eq!(s.ha.count("scene/turn_on"), s.ha.count("scene/create"));
    assert!(!room::left_behind(&s.store) && !s.account.signed_in());
    // What a version before this one left: nobody can put it back, so it does not hold up the end of every game
    std::fs::write(s.folder.join("room-active-hue"), "left\nright").unwrap();
    std::fs::write(s.folder.join("hue-before.json"), r#"{"left": {"hue:a": {"on": {"on": true}}}}"#).unwrap();
    room::recover(s.store.clone());
    assert!(!room::left_behind(&s.store) && !s.folder.join("hue-before.json").exists());
    page.stop();
}

/// Two ways to the same lamps at once would fight: the old way is done before the new one begins.
#[test]
fn only_one_way_to_the_room_is_used_at_a_time() {
    let s = Setup::new("one-way");
    s.sign_in();
    let bridge = paired(&s);
    s.store.update(&json!({"room_source": "ha"})).unwrap();
    let engine = s.engine(false, || None);
    engine.tell(Command::Test("police".into()));
    assert!(wait(6, || s.ha.count("light/turn_on") > 3));
    assert!(lock(&bridge.calls).is_empty());
    s.store.update(&json!({"room_source": "hue"})).unwrap();
    assert!(wait(8, || !lock(&bridge.calls).is_empty()));
    let ha = lock(&s.ha.calls).len();
    assert_eq!(lock(&s.ha.calls).last().unwrap().0, "scene/turn_on"); // put back, and nothing after it
    assert_eq!(s.ha.count("scene/turn_on"), s.ha.count("scene/create"));
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(lock(&s.ha.calls).len(), ha);
    s.store.update(&json!({"room_source": "ha"})).unwrap();
    assert!(wait(8, || lock(&s.ha.calls).len() > ha));
    let hue = lock(&bridge.calls).len();
    std::thread::sleep(Duration::from_millis(1000));
    assert_eq!(lock(&bridge.calls).len(), hue);
}
