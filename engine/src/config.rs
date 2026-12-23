//! The settings. One JSON file in the user's own settings folder, shared by the plugin and the settings
//! program. What a player may want to change by hand is also in an .ini beside each copy of the plugin.
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use std::{fs, io};

use serde_json::{Map, Value, json};
use vice_lights_core::settings::Settings;
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};
use windows::Win32::Storage::FileSystem::{MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::core::HSTRING;

use crate::lock;
use crate::win::Turn;

pub const PLACES: [&str; 4] = ["sky", "left", "right", "floor"];
pub const INI: &str = include_str!("ViceLights.ini");

pub fn defaults() -> Value {
    json!({
        "language": "auto",
        "port": 0,                 // of the settings page; 0 until one was found
        "exe": "",                 // where the settings program is: it puts the room's lights back after the game
        "openrgb_exe": "",         // OpenRGB, to start it when it does not run: found by `openrgb::find`, or chosen in the settings program
        "tools": {},               // by program that drives lights as well: "close" while we do, or "leave"
        "game_folders": [],        // folders of runners the user added by hand
        "menu_key": "end",
        "menu_pad": "none",        // the buttons of a controller that open the menu together, such as "ls+rs"
        "menu": true,              // whether the menu in the game can be opened
        "ha": {"url": "", "client_id": "", "refresh_token": "", "token": "",
            "values": ""},         // whether the game's values go there: "" not asked yet, "on", "off", or "hidden": no word about the integration they need
        "room_source": "",         // "ha" or "hue": the one way to the lights of the room
        "hue": {"ip": "", "id": "", "name": "", "key": ""},
        "lights": [],              // the lights the user chose, of both ways; no other is ever touched or listed
        "roles": {"sky": [], "left": [], "right": [], "floor": []}, // those lights by their place in the room
        "positions": [],           // [light, x, y] where the user put it in the picture of the room, 0 to 1
        "devices": {
            "icue": true, "chroma": false, "openrgb": true, "dualsense": true, "openrgb_host": "127.0.0.1", "openrgb_port": 6742,
            "skip": [],            // devices to leave alone, by a part of their name
            "off": [],             // single devices switched off, by the names `rig` gives them
            "also": [],            // devices of OpenRGB to use although iCUE has them too
            "counts": {},          // by device of iCUE: its lights, to know them when only OpenRGB is used
            "sockets": {},         // by device of OpenRGB: how many lights hang on each socket
        },
        "effects": {
            "enabled": true, "calm": false, "room": true, "gradient": true, "announce": true, "room_brightness": 100, "pc_brightness": 100,
            "normal_brightness": 100, "ambilight_brightness": 100, "police": true, "police_seconds": 0.5, "low_health": true,
            "low_health_percent": 30, "hit": true, "shots": true, "shots_strength": 70, "blasts": true, "blasts_strength": 100, "escaped": true, "dead": true, "cash": true, "character": true, "sky": true, "neon": true, "radio": true,
            "speed": true, "top_speed": 200, "damage": true, "flying": true, "jump": true, "water": true, "focus": true, "fire": true, "rain": true, "lightning": true, "interior": true,
            "sound": true, "sound_radio": true, "sound_indoors": true, "ambilight": false, "ambilight_screen": 0,
            // where each plays
            "police_at": ["pc", "sky", "lamps", "floor"],
            "low_health_at": ["pc", "sky", "lamps", "floor"],
            "hit_at": ["pc", "lamps"],
            "shots_at": ["pc", "lamps"],
            "blasts_at": ["pc", "sky", "lamps", "floor"],
            "escaped_at": ["pc", "sky", "lamps", "floor"],
            "dead_at": ["pc", "sky", "lamps", "floor"],
            "cash_at": ["lamps", "floor"],
            "character_at": ["pc", "sky", "lamps", "floor"],
            "sky_at": ["sky", "lamps", "floor"],
            "neon_at": ["lamps"],
            "radio_at": ["lamps"],
            "speed_at": ["floor"],
            "damage_at": ["pc", "floor"],
            "flying_at": ["pc", "sky", "lamps", "floor"],
            "jump_at": ["pc", "sky", "lamps", "floor"],
            "water_at": ["sky", "lamps", "floor"],
            "focus_at": ["sky", "lamps", "floor"],
            "fire_at": ["sky", "lamps", "floor"],
            "rain_at": ["sky", "lamps", "floor"],
            "lightning_at": ["sky"],
            "interior_at": ["sky", "lamps", "floor"],
            "sound_at": ["pc", "sky", "lamps", "floor"],
            "ambilight_at": ["pc", "sky", "lamps", "floor"],
        },
    })
}

/// The folder of the settings file. VICE_LIGHTS_HOME moves it, for tests and portable copies.
pub fn home() -> PathBuf {
    std::env::var_os("VICE_LIGHTS_HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("ViceLights"))
}

/// For what is not a setting, such as a downloaded OpenRGB. Tests have it beside their settings.
pub fn own_folder() -> PathBuf {
    std::env::var_os("VICE_LIGHTS_HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("ViceLights"))
}

/// `base` with `changes` laid over it. Keys `base` does not know and values of another kind are dropped.
fn merge(base: &mut Value, changes: &Value) {
    let (Some(base), Some(changes)) = (base.as_object_mut(), changes.as_object()) else { return };
    for (key, new) in changes {
        match base.get_mut(key) {
            // Names in here are the user's devices
            Some(old) if ["sockets", "counts", "tools"].contains(&key.as_str()) && new.is_object() => *old = new.clone(),
            Some(old) if old.is_object() => merge(old, new),
            Some(old) if std::mem::discriminant(old) == std::mem::discriminant(new) => *old = new.clone(),
            _ => {}
        }
    }
}

fn limit(data: &mut Value) {
    data["menu_key"] = key_name(data["menu_key"].as_str().unwrap_or_default()).into();
    let fx = &mut data["effects"];
    fx["police_seconds"] = fx["police_seconds"].as_f64().unwrap_or(0.5).clamp(0.4, 2.0).into(); // seizure risk below 0.4
    for (key, low, high) in [("room_brightness", 10.0, 100.0), ("pc_brightness", 5.0, 100.0), ("normal_brightness", 5.0, 100.0), ("ambilight_brightness", 5.0, 100.0), ("shots_strength", 5.0, 100.0), ("blasts_strength", 5.0, 100.0), ("low_health_percent", 5.0, 90.0), ("top_speed", 60.0, 400.0), ("ambilight_screen", 0.0, 15.0)] {
        fx[key] = (fx[key].as_f64().unwrap_or(low).clamp(low, high) as i64).into();
    }
    let mut lights: Vec<String> = texts(&data["lights"]).filter(|l| l.starts_with("light.") || l.starts_with(crate::hue::PREFIX)).map(str::to_owned).collect();
    lights.sort();
    lights.dedup();
    for place in PLACES {
        data["roles"][place] = texts(&data["roles"][place]).filter(|l| lights.iter().any(|x| x == l)).collect();
    }
    let spots: Vec<Value> = data["positions"].as_array().into_iter().flatten().filter_map(|p| match p.as_array()?.as_slice() {
        [light, x, y] if lights.iter().any(|l| light == l) => Some(json!([light, x.as_f64()?.clamp(0.0, 1.0), y.as_f64()?.clamp(0.0, 1.0)])),
        _ => None,
    }).collect();
    data["positions"] = spots.into();
    data["lights"] = lights.into();
}

/// The texts of a list.
pub fn texts(list: &Value) -> impl Iterator<Item = &str> {
    list.as_array().into_iter().flatten().filter_map(Value::as_str)
}

/// The switches the effects know, out of the settings.
pub fn effects(data: &Value) -> Settings {
    let mut fx = Settings::default();
    for (key, value) in data["effects"].as_object().into_iter().flatten() {
        fx.set(key, &value.to_string()); // the few it does not know belong to the room and the screen
    }
    fx
}

// -- the .ini ------------------------------------------------------------------------------------------

/// Settings from before version 0.8, where one switch each said what the PC and the room show.
fn migrate(data: &mut Value, had: &Value) {
    let fx = &had["effects"];
    if fx.get("police_at").is_some() {
        return;
    }
    let pc = json!("pc");
    if had["devices"]["ambient"] == true {
        for effect in ["sky", "neon", "radio", "speed", "water", "focus", "fire", "rain", "lightning", "interior", "cash"] {
            if let Some(places) = data["effects"][format!("{effect}_at")].as_array_mut() {
                places.insert(0, pc.clone());
            }
        }
    }
    for effect in ["sound", "ambilight"] {
        if let Some(places) = data["effects"][format!("{effect}_at")].as_array_mut() {
            places.retain(|p| fx[format!("{effect}_{}", if *p == pc { "pc" } else { "room" })] != false);
        }
    }
}

/// What the .ini beside the plugin holds: only what a mod manager is to show. The rest is in the settings file.
#[cfg(test)]
const IN_INI: [&str; 4] = ["menu", "menu_key", "ambilight", "equalizer"];

/// The place in the settings of a line of the .ini.
fn spot<'a>(data: &'a mut Value, key: &str) -> Option<&'a mut Value> {
    match key.to_lowercase().as_str() {
        "menu" | "menu_key" => data.get_mut(key.to_lowercase()),
        "ambilight" => data["effects"].get_mut("ambilight"),
        "equalizer" => data["effects"].get_mut("sound"),
        _ => None,
    }
}

fn line(text: &str) -> Option<(&str, &str)> {
    let (key, value) = text.split_once('=')?;
    let key = key.trim();
    (!key.is_empty() && !key.starts_with([';', '#', '['])).then(|| (key, value.trim()))
}

/// A key as it is kept: "alt+f1", "page up". Mod managers write "Alt+F1" and "Page Up".
pub fn key_name(value: &str) -> String {
    value.split('+').map(|part| part.trim().to_lowercase()).collect::<Vec<_>>().join("+")
}

/// And as it is shown.
pub fn key_shown(value: &str) -> String {
    let word = |w: &str| w.chars().take(1).flat_map(char::to_uppercase).chain(w.chars().skip(1)).collect::<String>();
    value.split('+').map(|part| part.split(' ').map(word).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("+")
}

fn read_ini(data: &mut Value, text: &str) {
    for (key, value) in text.trim_start_matches('\u{feff}').lines().filter_map(line) {
        let Some(old) = spot(data, key) else { continue };
        match (old.is_boolean(), value.to_lowercase().as_str()) {
            (true, "true" | "1" | "yes" | "on") => *old = true.into(),
            (true, "false" | "0" | "no" | "off") => *old = false.into(),
            (true, _) => {}
            (false, _) => *old = key_name(value).into(),
        }
    }
}

/// The user's .ini with new values: comments, order and lines of their own stay.
fn write_ini(data: &Value, text: &str) -> String {
    // Before version 0.9.9 the file held other settings: it is replaced
    let text = if text.contains("[Lights]") || text.contains("[Keys]") { INI } else { text };
    let mut data = data.clone();
    let mut left: Vec<&str> = INI.lines().filter_map(line).map(|l| l.0).collect();
    let mut show = |key: &str| {
        let value = spot(&mut data, key)?;
        Some(value.as_str().map_or_else(|| value.to_string(), key_shown))
    };
    let end = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out: Vec<String> = text.lines().map(|old| {
        let Some((key, _)) = line(old) else { return old.to_string() };
        left.retain(|k| !k.eq_ignore_ascii_case(key));
        match show(key) {
            Some(value) => format!("{}= {value}", &old[..old.find('=').unwrap()]).trim_end().to_string(),
            None => old.to_string(),
        }
    }).collect();
    // From an older version of the file: what it does not have yet
    out.extend(left.iter().filter_map(|k| Some(format!("{k} = {}", show(k)?))));
    out.join(end) + end
}

// -- the sign-in ---------------------------------------------------------------------------------------

const SEALED: &str = "sealed:";
const SECRETS: [(&str, &str); 3] = [("ha", "refresh_token"), ("ha", "token"), ("hue", "key")];

fn crypt(data: &[u8], seal: bool) -> Option<Vec<u8>> {
    let given = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr().cast_mut() };
    let mut made = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if seal {
            CryptProtectData(&given, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut made).ok()?;
        } else {
            CryptUnprotectData(&given, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut made).ok()?;
        }
        let out = std::slice::from_raw_parts(made.pbData, made.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(made.pbData.cast())));
        Some(out)
    }
}

/// Only this Windows user can open it again.
fn seal(text: &str) -> Option<String> {
    if text.is_empty() {
        return Some(String::new());
    }
    Some(SEALED.to_string() + &crypt(text.as_bytes(), true)?.iter().map(|b| format!("{b:02x}")).collect::<String>())
}

/// Also takes a text that was never sealed, from before version 0.6.
fn unseal(text: &str) -> String {
    let Some(hex) = text.strip_prefix(SEALED) else { return text.into() };
    let bytes: Option<Vec<u8>> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok()).collect();
    bytes.and_then(|b| crypt(&b, false)).and_then(|b| String::from_utf8(b).ok()).unwrap_or_default()
}

// -- the store -----------------------------------------------------------------------------------------

type Stamp = Vec<Option<SystemTime>>;

pub struct Store {
    pub folder: PathBuf,
    data: Mutex<Arc<Value>>,
    /// The .ini files, and when all files were last changed.
    files: Mutex<(Vec<PathBuf>, Stamp)>,
    /// One change at a time: the page's threads and the engine all make some.
    saving: Mutex<()>,
}

fn changed(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// By way of a file of this thread's own, whose number no other program has: nobody ever sees half a file.
fn replace(path: &Path, text: &str) -> io::Result<()> {
    let new = path.with_extension(format!("{}.tmp", unsafe { GetCurrentThreadId() }));
    let put = || unsafe { MoveFileExW(&HSTRING::from(new.as_path()), &HSTRING::from(path), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) }.map_err(io::Error::other);
    if let Err(why) = fs::write(&new, text) {
        let _ = fs::remove_file(new); // perhaps half of it, as on a full disk: it must not take the place of the old one
        return Err(why);
    }
    let mut done = put();
    // Windows refuses it while somebody reads the old one, which takes no time
    for _ in 0..10 {
        if done.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
        done = put();
    }
    if done.is_err() {
        let _ = fs::remove_file(new);
    }
    done
}

/// Why the saved settings are not known. They must not be taken for none then: the next save would replace the
/// sign-in and the choice of lights with nothing.
enum Lost {
    Unreadable(io::Error),
    /// No settings, or half of them.
    Broken,
}

/// What is saved; null when nothing ever was.
fn saved(path: &Path) -> Result<Value, Lost> {
    let text = match fs::read(path) {
        Err(why) if why.kind() == io::ErrorKind::NotFound => return Ok(Value::Null),
        text => text.map_err(Lost::Unreadable)?,
    };
    // Some editors put a mark in front
    serde_json::from_slice(text.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&text)).ok().filter(Value::is_object).ok_or(Lost::Broken)
}

impl Store {
    pub fn open(folder: PathBuf, inis: Vec<PathBuf>) -> Self {
        let store = Self { folder, data: Mutex::new(Arc::new(defaults())), files: Mutex::new((inis, vec![])), saving: Mutex::default() };
        store.reload();
        store
    }

    pub fn get(&self) -> Arc<Value> {
        lock(&self.data).clone()
    }

    /// The settings, unless they are being changed this moment. For a thread that must never wait.
    pub fn try_get(&self) -> Option<Arc<Value>> {
        self.data.try_lock().ok().map(|data| data.clone())
    }

    fn json(&self) -> PathBuf {
        self.folder.join("config.json")
    }

    /// The .ini files changed place: a copy of the plugin was put in or taken out.
    pub fn set_inis(&self, inis: Vec<PathBuf>) {
        lock(&self.files).0 = inis;
        self.reload();
    }

    /// Reads the files again if one was changed. Whether it was.
    pub fn reload(&self) -> bool {
        self.load().unwrap_or(false)
    }

    /// As `reload`. If the saved settings are lost, those in memory stay, and the next call tries again.
    fn load(&self) -> Result<bool, Lost> {
        let mut files = lock(&self.files);
        let saved_at = changed(&self.json());
        let stamp: Stamp = std::iter::once(saved_at).chain(files.0.iter().map(|p| changed(p))).collect();
        if stamp == files.1 {
            return Ok(false);
        }
        let had = saved(&self.json())?;
        let mut data = defaults();
        migrate(&mut data, &had);
        merge(&mut data, &had);
        for (part, key) in SECRETS {
            data[part][key] = unseal(data[part][key].as_str().unwrap_or_default()).into();
        }
        if data["lights"].as_array().is_some_and(Vec::is_empty) {
            // from before lights were chosen: the placed ones are the chosen ones
            data["lights"] = PLACES.iter().flat_map(|p| texts(&data["roles"][*p]).map(Value::from)).collect::<Vec<_>>().into();
        }
        // The newest .ini, when the user or a mod manager changed it after the settings were saved.
        if let Some(ini) = files.0.iter().filter(|p| changed(p) > saved_at).max_by_key(|p| changed(p)) {
            read_ini(&mut data, &fs::read_to_string(ini).unwrap_or_default());
        }
        limit(&mut data);
        files.1 = stamp;
        *lock(&self.data) = Arc::new(data);
        Ok(true)
    }

    /// Changes settings and saves them everywhere.
    pub fn update(&self, changes: &Value) -> Result<(), String> {
        let _one = lock(&self.saving);
        // The plugin and the settings program may both save. If the turn does not come, a change of the other one
        // may get lost, but no more than that
        let _turn = Turn::wait(&format!("Local\\ViceLights-config-{}", self.folder.to_string_lossy().to_lowercase().replace(['\\', '/', ':'], "_")), Duration::from_secs(3));
        // What was changed by hand or by the other one meanwhile stays
        match self.load() {
            Ok(_) => {}
            Err(Lost::Unreadable(why)) => return Err(format!("The settings could not be saved ({why}).")),
            Err(Lost::Broken) => {
                let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis();
                fs::rename(self.json(), self.folder.join(format!("config.broken-{now}.json"))).map_err(|e| format!("The settings could not be saved ({e})."))?;
            }
        }
        let mut data = (*self.get()).clone();
        merge(&mut data, changes);
        limit(&mut data);
        let mut kept = data.clone();
        for (part, key) in SECRETS {
            kept[part][key] = seal(data[part][key].as_str().unwrap_or_default()).ok_or("Windows could not protect the sign-in.")?.into();
        }
        let failed = |e: io::Error| format!("The settings could not be saved ({e}).");
        fs::create_dir_all(&self.folder).map_err(failed)?;
        replace(&self.json(), &format!("{kept:#}")).map_err(failed)?;
        let mut files = lock(&self.files);
        let mut problem = None;
        for path in &files.0 {
            let old = fs::read_to_string(path).unwrap_or_else(|_| INI.into());
            // Written even if it stays the same: the newest file counts.
            problem = replace(path, &write_ini(&data, &old)).err().map(|e| format!("{} could not be written ({e}).", path.display())).or(problem);
        }
        *lock(&self.data) = Arc::new(data);
        files.1 = std::iter::once(changed(&self.json())).chain(files.0.iter().map(|p| changed(p))).collect();
        problem.map_or(Ok(()), Err)
    }
}

/// Settings and changes to make in one object, by their path.
pub fn change(path: &[&str], value: impl Into<Value>) -> Value {
    path.iter().rev().fold(value.into(), |v, key| Value::Object(Map::from_iter([(key.to_string(), v)])))
}

#[cfg(test)]
mod tests {
    use super::*;
    use vice_lights_core::settings::Places;

    fn folder(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("vice-lights-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn the_ini_holds_four_lines_for_a_mod_manager_and_nothing_else() {
        let mut data = defaults();
        assert_eq!(INI.lines().filter_map(line).map(|l| l.0).collect::<Vec<_>>(), IN_INI);
        read_ini(&mut data, INI);
        assert_eq!(data, defaults());
        assert_eq!(write_ini(&data, INI), INI);
        // As a mod manager writes them, and what is not this file's business
        read_ini(&mut data, "Menu_Key = Alt+F1\nmenu = off\nAmbilight = True\nequalizer = no\nmenu_pad = rb+ls\ncalm = true\nexe = c:\\evil.exe");
        assert_eq!((&data["menu_key"], &data["menu"], &data["effects"]["ambilight"], &data["effects"]["sound"]), (&json!("alt+f1"), &json!(false), &json!(true), &json!(false)));
        assert_eq!((&data["menu_pad"], &data["effects"]["calm"], &data["exe"]), (&json!("none"), &json!(false), &json!("")));
        let text = write_ini(&data, INI);
        assert!(text.contains("\nmenu = false\n") && text.contains("\nmenu_key = Alt+F1\n") && text.contains("\nambilight = true\n") && text.contains("\nequalizer = false\n"), "{text}");
        // The files of older versions are replaced: every setting, or the keys of 0.9.8
        for old in ["[Lights]\nicue = true\n[Effects]\npolice = true\nambilight = false\n", "[Keys]\nmenu = true\nmenu_key = End\nambilight_key = Page Up\n"] {
            let new = write_ini(&data, old);
            assert!(!new.contains("police") && !new.contains("ambilight_key") && new.contains("menu_key = Alt+F1") && new.contains("ambilight = true") && new.starts_with(INI.lines().next().unwrap()), "{new}");
        }
    }

    #[test]
    fn settings_stay_within_safe_limits_and_the_sign_in_is_sealed() {
        let dir = folder("limits");
        let store = Store::open(dir.clone(), vec![]);
        store.update(&json!({"effects": {"police_seconds": 0.05, "calm": true, "unknown": 1, "hit": "no"}, "lights": ["light.a", "switch.fan", "light.a"],
            "roles": {"sky": ["switch.fan", "light.a", "light.b"]}, "positions": [["light.a", 0.5, 7], ["light.b", 0, 0], ["light.a"]],
            "ha": {"url": "http://ha:8123", "token": "secret-token"}})).unwrap();
        let text = fs::read_to_string(dir.join("config.json")).unwrap();
        assert!(!text.contains("secret-token") && text.contains(SEALED));
        let data = Store::open(dir.clone(), vec![]).get();
        assert_eq!((&data["effects"]["police_seconds"], &data["effects"]["calm"], &data["effects"]["hit"]), (&json!(0.4), &json!(true), &json!(true)));
        assert!(data["effects"].get("unknown").is_none());
        assert_eq!((&data["lights"], &data["roles"]["sky"]), (&json!(["light.a"]), &json!(["light.a"])));
        assert_eq!(data["positions"], json!([["light.a", 0.5, 1.0]]));
        assert_eq!(data["ha"]["token"], "secret-token");
        // From an older version, not sealed yet
        fs::write(dir.join("config.json"), r#"{"ha": {"token": "plain"}, "roles": {"left": ["light.z"]}}"#).unwrap();
        let data = Store::open(dir.clone(), vec![]).get();
        assert_eq!((&data["ha"]["token"], &data["lights"]), (&json!("plain"), &json!(["light.z"])));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_broken_file_is_put_aside_and_what_is_known_stays() {
        let dir = folder("broken");
        let json = dir.join("config.json");
        let half = r#"{"lights": ["light.a"], "ha": {"token": "pl"#;
        fs::write(&json, half).unwrap();
        // Nothing is known yet: the next save must not take the last of it
        let store = Store::open(dir.clone(), vec![]);
        store.update(&json!({"lights": ["light.b"], "ha": {"token": "secret"}})).unwrap();
        let aside = || fs::read_dir(&dir).unwrap().flatten().filter(|f| f.file_name().to_string_lossy().contains("broken")).map(|f| fs::read_to_string(f.path()).unwrap()).collect::<Vec<_>>();
        assert_eq!(aside(), [half]);
        // Broken while we run: what is in memory is kept, and saved
        fs::write(&json, "").unwrap();
        store.reload();
        assert_eq!(store.get()["ha"]["token"], "secret");
        store.update(&json!({"effects": {"calm": true}})).unwrap();
        let data = Store::open(dir.clone(), vec![]).get();
        assert_eq!((&data["ha"]["token"], &data["lights"], &data["effects"]["calm"]), (&json!("secret"), &json!(["light.b"]), &json!(true)));
        fs::remove_dir_all(dir).unwrap();
    }

    /// The plugin and the settings program each have a store of their own for the same file.
    #[test]
    fn two_that_save_at_once_lose_nothing() {
        let dir = folder("two");
        std::thread::scope(|s| {
            for key in ["room_brightness", "pc_brightness"] {
                let store = Store::open(dir.clone(), vec![]);
                s.spawn(move || {
                    for n in 11..=60 {
                        store.update(&json!({"effects": {key: n}})).unwrap();
                        std::thread::sleep(Duration::from_millis(2));
                        store.reload();
                        assert_eq!(store.get()["effects"][key], n, "the other one saved over it");
                    }
                });
            }
        });
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1); // nothing temporary is left
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn settings_from_before_places_were_chosen_carry_over() {
        let dir = folder("migrate");
        fs::write(dir.join("config.json"), r#"{"devices": {"ambient": true}, "effects": {"sound_pc": false, "ambilight_room": false, "calm": true}}"#).unwrap();
        let store = Store::open(dir.clone(), vec![]);
        let fx = effects(&store.get());
        assert!(fx.calm && fx.neon_at == Places::PC.and(Places::LAMPS) && fx.sky_at == Places::ALL && fx.hit_at == Places::PC.and(Places::LAMPS));
        assert_eq!((fx.sound_at, fx.ambilight_at), (Places::ROOM, Places::PC));
        store.update(&json!({"effects": {"neon_at": ["floor"]}})).unwrap(); // and only once
        assert_eq!(effects(&Store::open(dir.clone(), vec![]).get()).neon_at, Places::FLOOR);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_could_not_be_written_whole_does_not_replace_the_old_file() {
        let folder = std::env::temp_dir().join(format!("vice-lights-replace-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let (path, new) = (folder.join("config.json"), folder.join(format!("config.{}.tmp", unsafe { GetCurrentThreadId() })));
        fs::write(&path, "old").unwrap();
        fs::write(&new, "ha").unwrap();
        let held = std::os::windows::fs::OpenOptionsExt::share_mode(fs::OpenOptions::new().read(true), 5).open(&new).unwrap(); // may be read and moved, not written
        assert!(replace(&path, "half of it").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "old");
        drop(held);
        replace(&path, "whole").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "whole");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_change_by_hand_counts_and_survives_the_next_save() {
        let dir = folder("ini");
        let ini = dir.join("ViceLights.ini");
        fs::write(&ini, INI.replace('\n', "\r\n") + "; my own note\r\nmine = 1\r\n").unwrap();
        let store = Store::open(dir.clone(), vec![ini.clone()]);
        store.update(&json!({"effects": {"calm": true}, "menu_key": "f9"})).unwrap();
        let text = fs::read_to_string(&ini).unwrap();
        assert!(text.contains("menu_key = F9\r\n") && !text.contains("calm") && text.ends_with("; my own note\r\nmine = 1\r\n"), "{text}");
        assert!(!store.reload());
        std::thread::sleep(std::time::Duration::from_millis(30));
        fs::write(&ini, text.replace("menu_key = F9", "menu_key=Alt+F1").replace("menu = true", "menu = no").replace("ambilight = false", "ambilight = on")).unwrap();
        assert!(store.reload());
        let data = store.get();
        assert_eq!((&data["menu_key"], &data["menu"], &data["effects"]["ambilight"], &data["effects"]["calm"]), (&json!("alt+f1"), &json!(false), &json!(true), &json!(true)));
        store.update(&json!({"effects": {"hit": false, "sound": false}})).unwrap();
        assert!(fs::read_to_string(&ini).unwrap().contains("equalizer = false\r\n"));
        let again = Store::open(dir.clone(), vec![ini]).get();
        assert_eq!((&again["menu_key"], &again["menu"], &again["effects"]["ambilight"], &again["effects"]["hit"]), (&json!("alt+f1"), &json!(false), &json!(true), &json!(false)));
        fs::remove_dir_all(dir).unwrap();
    }
}
