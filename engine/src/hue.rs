//! Philips Hue without Home Assistant: straight to the bridge in the home, over its API v2.
//!
//! The bridge has no way to remember a light, so what a light was like is kept in a file of ours until it is
//! put back. That file also helps after a crash.
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};
use ureq::tls::{TlsConfig, TlsProvider};
use vice_lights_core::effects::{Look, Rgb};

use crate::config::Store;
use crate::lock;
use crate::room::Bridge;

pub const PREFIX: &str = "hue:";

/// Its own certificate is not one Windows knows, so it cannot be checked: the bridge is only spoken to at an
/// address in the user's own network.
fn agent(seconds: u64) -> ureq::Agent {
    let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).disable_verification(true).build();
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(seconds))).http_status_as_error(false).proxy(None).tls_config(tls).build().new_agent()
}

/// Whether an address can be a bridge: a private one, never somewhere on the internet.
fn at_home(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_private() || ip.is_link_local() || ip.is_loopback(),
        IpAddr::V6(_) => false,
    }
}

/// "192.168.1.2" as the user types it; a port only for tests.
fn base(address: &str) -> Result<String, String> {
    let bad = || "That is not the address of a Hue bridge. Example: 192.168.1.20".to_string();
    let address = address.trim().trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/');
    let (host, port) = address.split_once(':').map_or((address, None), |(h, p)| (h, Some(p)));
    let ip: IpAddr = host.parse().map_err(|_| bad())?;
    if !at_home(ip) || port.is_some_and(|p| p.parse::<u16>().is_err()) {
        return Err(bad());
    }
    // A bridge speaks https; the stand-in of the tests does not
    Ok(if port.is_some() && ip.is_loopback() { format!("http://{address}") } else { format!("https://{host}") })
}

fn answer(sent: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Value, String> {
    let away = |e: ureq::Error| format!("The Hue bridge cannot be reached ({e}).");
    let mut got = sent.map_err(away)?;
    let (code, text) = (got.status().as_u16(), got.body_mut().with_config().limit(16 << 20).read_to_string().map_err(away)?);
    let value: Value = serde_json::from_str(&text).unwrap_or_default();
    match code {
        200..=299 => Ok(value),
        401 | 403 => Err("The Hue bridge does not know this program any more. Connect it again.".into()),
        429 | 503 => Err("The Hue bridge is busy.".into()),
        code => Err(value["errors"][0]["description"].as_str().map_or(format!("The Hue bridge answered with error {code}."), |d| format!("The Hue bridge says: {d}."))),
    }
}

/// Asks who is there: name, id and address of a bridge.
fn look(address: &str) -> Option<Value> {
    let v = answer(agent(3).get(format!("{}/api/0/config", base(address).ok()?)).call()).ok()?;
    let id = v["bridgeid"].as_str()?;
    Some(json!({"ip": address, "id": id.to_lowercase(), "name": v["name"].as_str().unwrap_or("Hue Bridge"), "model": v["modelid"]}))
}

/// The addresses that answer "a Hue bridge is here" in the local network.
fn listen() -> Vec<Ipv4Addr> {
    // One question by multicast DNS: PTR _hue._tcp.local, with an answer straight to us wanted
    let mut ask = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for part in ["_hue", "_tcp", "local"] {
        ask.push(part.len() as u8);
        ask.extend(part.as_bytes());
    }
    ask.extend([0, 0, 12, 0x80, 1]);
    let mut found = vec![];
    // From every network this computer is in
    let sockets: Vec<UdpSocket> = crate::win::addresses().into_iter().filter_map(|ip| UdpSocket::bind((ip, 0)).ok()).collect();
    for _ in 0..2 {
        for s in &sockets {
            let _ = s.set_nonblocking(true);
            let _ = s.send_to(&ask, ("224.0.0.251", 5353));
        }
        let until = Instant::now() + Duration::from_millis(900);
        while Instant::now() < until {
            let mut data = [0; 2048];
            for s in &sockets {
                if let Ok((n, from)) = s.recv_from(&mut data)
                    && data[..n].windows(4).any(|w| w == b"_hue")
                    && let IpAddr::V4(ip) = from.ip()
                    && !found.contains(&ip)
                {
                    found.push(ip);
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    found
}

/// Every bridge in the user's network.
pub fn discover() -> Vec<Value> {
    let asked: Vec<_> = listen().into_iter().map(|ip| std::thread::spawn(move || look(&ip.to_string()))).collect();
    asked.into_iter().filter_map(|t| t.join().ok().flatten()).collect()
}

/// Asks the bridge for a key. Ok(false): its button was not pressed yet.
pub fn pair(store: &Store, address: &str) -> Result<bool, String> {
    let bridge = look(address).ok_or("No Hue bridge answers at this address.")?;
    let name = format!("vice_lights#{}", std::env::var("COMPUTERNAME").unwrap_or("pc".into()).chars().take(19).collect::<String>());
    let got = answer(agent(5).post(format!("{}/api", base(address)?)).header("Content-Type", "application/json").send(json!({"devicetype": name}).to_string()))?;
    if got[0]["error"]["type"] == 101 {
        return Ok(false);
    }
    let key = got[0]["success"]["username"].as_str().ok_or_else(|| got[0]["error"]["description"].as_str().map_or("The Hue bridge gave no key.".to_string(), |d| format!("The Hue bridge says: {d}.")))?;
    store.update(&json!({"room_source": "hue", "hue": {"ip": bridge["ip"], "id": bridge["id"], "name": bridge["name"], "key": key}}))?;
    Ok(true)
}

/// A colour as the bridge wants it: a point in the CIE diagram.
fn xy(color: Rgb) -> (f64, f64) {
    let [r, g, b] = color.map(|v| {
        let v = f64::from(v) / 255.0;
        if v > 0.04045 { ((v + 0.055) / 1.055).powf(2.4) } else { v / 12.92 }
    });
    let x = 0.4124 * r + 0.3576 * g + 0.1805 * b;
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let z = 0.0193 * r + 0.1192 * g + 0.9505 * b;
    let sum = x + y + z;
    if sum <= 0.0 { (0.3127, 0.329) } else { (x / sum, y / sum) }
}

/// What a light is like, as what to send to make it so again.
fn state(light: &Value) -> Value {
    let mut out = Map::new();
    out.insert("on".into(), json!({"on": light["on"]["on"] == true}));
    if let Some(level) = light["dimming"]["brightness"].as_f64() {
        out.insert("dimming".into(), json!({"brightness": level}));
    }
    let effect = light["effects"]["status"].as_str().filter(|e| *e != "no_effect");
    if let Some(effect) = effect {
        out.insert("effects".into(), json!({"effect": effect}));
    } else if light["color_temperature"]["mirek_valid"] == true {
        out.insert("color_temperature".into(), json!({"mirek": light["color_temperature"]["mirek"]}));
    } else if light["color"]["xy"].is_object() {
        out.insert("color".into(), json!({"xy": light["color"]["xy"]}));
    }
    out.into()
}

pub struct Hue {
    store: Arc<Store>,
    agent: ureq::Agent,
    /// What each place was like before, by light.
    before: Mutex<HashMap<String, Value>>,
}

impl Hue {
    pub fn new(store: Arc<Store>) -> Self {
        let hue = Self { store, agent: agent(5), before: Mutex::default() };
        let text = std::fs::read_to_string(hue.file()).unwrap_or_default();
        *lock(&hue.before) = serde_json::from_str(&text).unwrap_or_default();
        hue
    }

    fn file(&self) -> PathBuf {
        self.store.folder.join("hue-before.json")
    }

    fn keep(&self, before: &HashMap<String, Value>) {
        if before.is_empty() {
            let _ = std::fs::remove_file(self.file());
        } else {
            let _ = std::fs::create_dir_all(&self.store.folder);
            let _ = std::fs::write(self.file(), json!(before).to_string());
        }
    }

    fn access(&self) -> Result<(String, String), String> {
        let data = self.store.get();
        let text = |k: &str| data["hue"][k].as_str().unwrap_or_default().to_string();
        let (ip, key) = (text("ip"), text("key"));
        if ip.is_empty() || key.is_empty() {
            return Err("Not connected to a Hue bridge.".into());
        }
        Ok((base(&ip)?, key))
    }

    fn get(&self, what: &str) -> Result<Vec<Value>, String> {
        let (base, key) = self.access()?;
        let v = answer(self.agent.get(format!("{base}/clip/v2/resource/{what}")).header("hue-application-key", &key).call())?;
        Ok(v["data"].as_array().cloned().unwrap_or_default())
    }

    fn put(&self, light: &str, body: &Value) -> Result<(), String> {
        let (base, key) = self.access()?;
        let id = light.trim_start_matches(PREFIX);
        let request = self.agent.put(format!("{base}/clip/v2/resource/light/{id}")).header("hue-application-key", &key).header("Content-Type", "application/json");
        answer(request.send(body.to_string())).map(drop)
    }

    fn one(&self, light: &str) -> Result<Value, String> {
        self.get(&format!("light/{}", light.trim_start_matches(PREFIX)))?.into_iter().next().ok_or("The Hue bridge does not know this light any more.".into())
    }
}

/// Lets go of the bridge. Its own list of programs keeps the entry until the user removes it in the Hue app.
pub fn forget(store: &Store) -> Result<(), String> {
    store.update(&json!({"hue": {"ip": "", "id": "", "name": "", "key": ""}}))
}

impl Bridge for Hue {
    fn prefix(&self) -> &'static str {
        PREFIX
    }

    fn marker(&self) -> &'static str {
        "room-active-hue"
    }

    fn ready(&self) -> bool {
        self.access().is_ok()
    }

    fn lights(&self) -> Result<Vec<Value>, String> {
        let lights = self.get("light")?;
        // the rooms, so that the list is easier to read
        let mut rooms: HashMap<String, String> = HashMap::new();
        for room in self.get("room").unwrap_or_default() {
            for child in room["children"].as_array().into_iter().flatten() {
                rooms.insert(child["rid"].as_str().unwrap_or_default().into(), room["metadata"]["name"].as_str().unwrap_or_default().into());
            }
        }
        let mut out: Vec<Value> = lights.iter().filter_map(|l| {
            let id = l["id"].as_str()?;
            Some(json!({
                "id": format!("{PREFIX}{id}"),
                "name": l["metadata"]["name"].as_str().unwrap_or(id),
                "area": rooms.get(l["owner"]["rid"].as_str().unwrap_or_default()).map_or("", String::as_str),
                "color": l["color"].is_object(),
                "effects": l["effects"]["effect_values"].as_array().cloned().unwrap_or_default(),
                "on": l["on"]["on"] == true,
                "group": false,
            }))
        }).collect();
        out.sort_by_key(|l| (l["color"] == false, l["area"].to_string(), l["name"].to_string().to_lowercase()));
        Ok(out)
    }

    fn remember(&self, place: &str, lights: &[String]) -> Result<(), String> {
        let mut states = Map::new();
        for light in lights {
            states.insert(light.clone(), state(&self.one(light)?));
        }
        let mut before = lock(&self.before);
        before.insert(place.into(), states.into());
        self.keep(&before);
        Ok(())
    }

    fn restore(&self, place: &str) -> Result<(), String> {
        let states = lock(&self.before).get(place).cloned().unwrap_or_default();
        let mut done = Ok(());
        for (light, state) in states.as_object().into_iter().flatten() {
            let mut body = state.clone();
            if body.get("effects").is_none() {
                // Ours may still play. An effect takes no time to change, so it goes first.
                let _ = self.put(light, &json!({"effects": {"effect": "no_effect"}}));
                body["dynamics"] = json!({"duration": 2000});
            }
            done = self.put(light, &body).and(done);
        }
        if done.is_ok() {
            let mut before = lock(&self.before);
            before.remove(place);
            self.keep(&before);
        }
        done
    }

    fn drop_remembered(&self) {
        let mut before = lock(&self.before);
        before.clear();
        self.keep(&before);
    }

    fn set(&self, lights: &[String], look: &Look, effect: Option<&str>, stop: bool) -> Result<(), String> {
        let (x, y) = xy(look.color);
        let level = (look.level / 255.0 * 100.0).clamp(1.0, 100.0);
        for light in lights {
            if stop {
                self.put(light, &json!({"effects": {"effect": "no_effect"}}))?;
            }
            self.put(light, &match effect {
                None if look.level <= 0.0 => json!({"on": {"on": false}, "dynamics": {"duration": (look.seconds * 1000.0).round() as u32}}),
                Some(effect) => json!({"on": {"on": true}, "effects": {"effect": effect}}),
                None => json!({
                    "on": {"on": true}, "dimming": {"brightness": (level * 10.0).round() / 10.0}, "color": {"xy": {"x": (x * 1e4).round() / 1e4, "y": (y * 1e4).round() / 1e4}},
                    "dynamics": {"duration": (look.seconds * 1000.0).round() as u32},
                }),
            })?;
        }
        Ok(())
    }

    fn off(&self, light: &str) -> Result<bool, String> {
        Ok(self.one(light)?["on"]["on"] == false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_address_at_home_can_be_a_bridge() {
        assert_eq!(base(" 192.168.2.40/ ").unwrap(), "https://192.168.2.40");
        assert_eq!(base("http://10.0.0.9").unwrap(), "https://10.0.0.9");
        for bad in ["", "8.8.8.8", "hue.example", "192.168.2.40.evil.example", "192.168.2.40:x", "https://user@192.168.2.40"] {
            assert!(base(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn colours_become_points_and_states_can_be_sent_back() {
        let near = |(x, y): (f64, f64), (a, b): (f64, f64)| (x - a).abs() < 0.002 && (y - b).abs() < 0.002;
        assert!(near(xy([255, 0, 0]), (0.64, 0.33)) && near(xy([0, 0, 255]), (0.15, 0.06)) && near(xy([255; 3]), (0.3127, 0.329)) && near(xy([0; 3]), (0.3127, 0.329)));
        let light = json!({"id": "x", "on": {"on": false}, "dimming": {"brightness": 40.5, "min_dim_level": 1}, "color": {"xy": {"x": 0.3, "y": 0.2}, "gamut_type": "C"},
            "color_temperature": {"mirek": 300, "mirek_valid": true}, "effects": {"status": "no_effect"}});
        assert_eq!(state(&light), json!({"on": {"on": false}, "dimming": {"brightness": 40.5}, "color_temperature": {"mirek": 300}}));
        let mut light = light;
        light["color_temperature"]["mirek_valid"] = json!(false);
        assert_eq!(state(&light)["color"], json!({"xy": {"x": 0.3, "y": 0.2}}));
        light["effects"]["status"] = json!("candle");
        assert_eq!((&state(&light)["effects"], state(&light).get("color")), (&json!({"effect": "candle"}), None));
    }
}
