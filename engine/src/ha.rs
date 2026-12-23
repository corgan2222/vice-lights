//! Home Assistant: signing in, and its lights.
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use vice_lights_core::effects::Look;

use crate::config::{Store, texts};
use crate::lock;
use crate::room::Bridge;

const COLOR_MODES: [&str; 5] = ["rgb", "rgbw", "rgbww", "hs", "xy"];
const GUESSES: [&str; 3] = ["http://homeassistant.local:8123", "http://homeassistant:8123", "http://localhost:8123"];

/// PS Export Bridge there: it makes sensors of the game's values, those of a PS5 and ours.
const INTEGRATION: &str = "ps_export_bridge";
pub const TOO_OLD: &str = "PS Export Bridge in your Home Assistant is too old for this. Update it there first.";

pub fn clean_url(url: &str) -> Result<String, String> {
    let url = url.trim();
    let url = if url.contains("://") { url.to_string() } else { format!("http://{url}") };
    let (scheme, rest) = url.split_once("://").unwrap();
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let ok = ["http", "https"].contains(&scheme) && !host.is_empty() && !host.contains(['@', ' ', '\\']);
    ok.then(|| format!("{scheme}://{host}")).ok_or("That is not a web address. Example: http://homeassistant.local:8123".into())
}

enum Body<'a> {
    None,
    Json(&'a Value),
    Form(&'a [(&'a str, &'a str)]),
    Delete,
}

pub fn encode(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

fn request(url: &str, body: Body, token: Option<&str>, seconds: u64) -> Result<String, String> {
    let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
    let agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(seconds))).http_status_as_error(false).proxy(None).tls_config(tls).build().new_agent();
    let bearer = token.map(|t| format!("Bearer {t}"));
    let host = url.split('/').nth(2).unwrap_or(url);
    let answer = match body {
        Body::None => {
            let r = agent.get(url);
            if let Some(b) = &bearer { r.header("Authorization", b) } else { r }.call()
        }
        Body::Delete => {
            let r = agent.delete(url);
            if let Some(b) = &bearer { r.header("Authorization", b) } else { r }.call()
        }
        body => {
            let r = agent.post(url);
            let r = if let Some(b) = &bearer { r.header("Authorization", b) } else { r };
            let (kind, text) = match body {
                Body::Form(f) => ("application/x-www-form-urlencoded", f.iter().map(|(k, v)| format!("{k}={}", encode(v))).collect::<Vec<_>>().join("&")),
                Body::Json(v) => ("application/json", v.to_string()),
                Body::None | Body::Delete => unreachable!(),
            };
            r.header("Content-Type", kind).send(text)
        }
    };
    let away = |e: ureq::Error| format!("Home Assistant cannot be reached at {host} ({e}).");
    let mut answer = answer.map_err(away)?;
    match answer.status().as_u16() {
        200..=299 => answer.body_mut().with_config().limit(32 << 20).read_to_string().map_err(away),
        400 | 401 | 403 => Err("Home Assistant refused the sign-in. Sign in again.".into()),
        code => Err(format!("Home Assistant answered with error {code}.")),
    }
}

fn parsed(text: String) -> Result<Value, String> {
    if text.is_empty() { Ok(Value::Null) } else { serde_json::from_str(&text).map_err(|_| "That address answers, but not as Home Assistant.".into()) }
}

fn is_home_assistant(url: &str) -> bool {
    // a list in older versions, {"providers": [...]} in newer ones
    request(&format!("{url}/auth/providers"), Body::None, None, 2).and_then(parsed).is_ok_and(|v| v.is_array() || v.get("providers").is_some())
}

/// The first usual address that answers as Home Assistant, or "".
pub fn discover() -> &'static str {
    let probes = GUESSES.map(|url| std::thread::spawn(move || is_home_assistant(url)));
    let found = probes.map(|p| p.join().unwrap_or(false));
    GUESSES.into_iter().zip(found).find(|f| f.1).map_or("", |f| f.0)
}

/// The sign-in. Home Assistant's own login page does the work: this mod never sees the password.
/// A long-lived token typed in by hand works too.
pub struct Account {
    store: Arc<Store>,
    access: Mutex<Option<(String, Instant)>>,
    /// A sign-in under way: its secret, the address and our own name.
    pending: Mutex<Option<(String, String, String)>>,
}

impl Account {
    pub fn new(store: Arc<Store>) -> Self {
        Self { store, access: Mutex::default(), pending: Mutex::default() }
    }

    fn text(&self, key: &str) -> String {
        self.store.get()["ha"][key].as_str().unwrap_or_default().to_string()
    }

    pub fn signed_in(&self) -> bool {
        !self.text("url").is_empty() && !(self.text("refresh_token").is_empty() && self.text("token").is_empty())
    }

    /// The address of Home Assistant's login page for this mod; `origin` is our own settings page.
    pub fn begin(&self, url: &str, origin: &str, secret: String) -> Result<String, String> {
        let url = clean_url(url)?;
        if !is_home_assistant(&url) {
            return Err(format!("No Home Assistant answers at {url}."));
        }
        let client = format!("{origin}/");
        let go = format!("{url}/auth/authorize?client_id={}&redirect_uri={}&state={}&response_type=code", encode(&client), encode(&format!("{origin}/ha/callback")), encode(&secret));
        *lock(&self.pending) = Some((secret, url, client));
        Ok(go)
    }

    fn keep(&self, answer: &Value) -> Result<String, String> {
        let access = answer["access_token"].as_str().ok_or("Home Assistant did not finish the sign-in.")?.to_string();
        let time = Duration::from_secs(answer["expires_in"].as_u64().unwrap_or(1800).saturating_sub(60));
        *lock(&self.access) = Some((access.clone(), Instant::now() + time));
        Ok(access)
    }

    pub fn finish(&self, code: &str, secret: &str) -> Result<(), String> {
        let started = lock(&self.pending).take_if(|p| p.0 == secret);
        let (_, url, client) = started.ok_or("That sign-in was not started here. Try again.")?;
        let form = [("grant_type", "authorization_code"), ("code", code), ("client_id", &client)];
        let answer = parsed(request(&format!("{url}/auth/token"), Body::Form(&form), None, 6)?)?;
        self.keep(&answer)?;
        self.store.update(&json!({"ha": {"url": url, "client_id": client, "refresh_token": answer["refresh_token"], "token": ""}}))
    }

    pub fn use_token(&self, url: &str, token: &str) -> Result<(), String> {
        let (url, token) = (clean_url(url)?, token.trim());
        request(&format!("{url}/api/"), Body::None, Some(token), 6)?; // fails here, with a reason, when either is wrong
        *lock(&self.access) = None;
        self.store.update(&json!({"ha": {"url": url, "client_id": "", "refresh_token": "", "token": token}}))
    }

    pub fn sign_out(&self) -> Result<(), String> {
        let refresh = self.text("refresh_token");
        if !refresh.is_empty() {
            // tell Home Assistant to forget this sign-in
            let _ = request(&format!("{}/auth/token", self.text("url")), Body::Form(&[("token", &refresh), ("action", "revoke")]), None, 6);
        }
        *lock(&self.access) = None;
        // Another Home Assistant may be next, and it is asked about by itself
        self.store.update(&json!({"ha": {"client_id": "", "refresh_token": "", "token": "", "values": ""}}))
    }

    fn token(&self) -> Result<String, String> {
        let (token, refresh) = (self.text("token"), self.text("refresh_token"));
        if !token.is_empty() {
            return Ok(token);
        }
        if refresh.is_empty() {
            return Err("Not signed in to Home Assistant.".into());
        }
        if let Some((access, until)) = &*lock(&self.access)
            && Instant::now() < *until
        {
            return Ok(access.clone());
        }
        let client = self.text("client_id");
        let form = [("grant_type", "refresh_token"), ("refresh_token", &refresh), ("client_id", &client)];
        self.keep(&parsed(request(&format!("{}/auth/token", self.text("url")), Body::Form(&form), None, 6)?)?)
    }

    fn get(&self, path: &str) -> Result<Value, String> {
        parsed(request(&(self.text("url") + path), Body::None, Some(&self.token()?), 6)?)
    }

    fn post(&self, path: &str, body: &Value) -> Result<String, String> {
        request(&(self.text("url") + path), Body::Json(body), Some(&self.token()?), 6)
    }

    /// How far Home Assistant is ready for the game's values: "ready", "empty" (the integration is installed but not
    /// set up for the game), "old" (it cannot take them yet) or "missing".
    pub fn integration(&self) -> Result<&'static str, String> {
        if let Ok(answer) = self.get(&format!("/api/{INTEGRATION}/game"))
            && answer["api"].is_u64()
        {
            return Ok(if answer["ready"] == true { "ready" } else { "empty" });
        }
        let has = |list: &Value| texts(list).any(|name| name == INTEGRATION);
        if has(&self.get("/api/config")?["components"]) {
            return Ok("old");
        }
        Ok(if has(&self.get("/api/config/config_entries/flow_handlers")?) { "empty" } else { "missing" })
    }

    /// Adds the game to the integration, as "Add integration" in Home Assistant does it.
    pub fn set_up_integration(&self) -> Result<(), String> {
        const FLOW: &str = "/api/config/config_entries/flow";
        let start = parsed(self.post(FLOW, &json!({"handler": INTEGRATION})).map_err(|why| {
            if why.contains("refused") { "Your account in Home Assistant may not add integrations. Someone who may adds PS Export Bridge there and chooses GTA VI on a PC.".into() } else { why }
        })?)?;
        let flow = format!("{FLOW}/{}", start["flow_id"].as_str().unwrap_or_default());
        if !texts(&start["menu_options"]).any(|option| option == "pc") {
            let _ = request(&(self.text("url") + &flow), Body::Delete, Some(&self.token()?), 6); // nothing is left half done
            return Err(TOO_OLD.into());
        }
        let done = parsed(self.post(&flow, &json!({"next_step_id": "pc"}))?)?;
        let there = done["type"] == "create_entry" || done["reason"] == "already_configured";
        there.then_some(()).ok_or("Home Assistant did not add the integration.".into())
    }

    /// The game's values, see `share`. Not long: a plugin that is loaded anew waits for it, and the game with it.
    pub fn share(&self, values: &Value) -> Result<(), String> {
        request(&format!("{}/api/{INTEGRATION}/game", self.text("url")), Body::Json(values), Some(&self.token()?), 3).map(drop)
    }

    fn service(&self, name: &str, body: Value) -> Result<(), String> {
        self.post(&format!("/api/services/{name}"), &body).map(drop)
    }
}

fn scene(place: &str) -> String {
    format!("vice_lights_before_{place}")
}

impl Bridge for Account {
    fn prefix(&self) -> &'static str {
        "light."
    }

    fn marker(&self) -> &'static str {
        "room-active"
    }

    fn ready(&self) -> bool {
        self.signed_in()
    }

    /// Every light, the ones with colour first.
    fn lights(&self) -> Result<Vec<Value>, String> {
        let states = self.get("/api/states")?;
        // the rooms, so that the list is easier to read; not every sign-in may ask this
        let template = "{% for s in states.light %}{{ s.entity_id }}={{ area_name(s.entity_id) or '' }}\n{% endfor %}";
        let lines = self.post("/api/template", &json!({"template": template})).unwrap_or_default();
        let areas: HashMap<&str, &str> = lines.lines().filter_map(|l| l.trim().split_once('=')).collect();
        let mut out: Vec<Value> = states.as_array().into_iter().flatten().filter_map(|s| {
            let id = s["entity_id"].as_str().filter(|id| id.starts_with("light.") && s["state"] != "unavailable")?;
            let a = &s["attributes"];
            Some(json!({
                "id": id,
                "name": a["friendly_name"].as_str().unwrap_or(id),
                "area": areas.get(id).unwrap_or(&""),
                "color": texts(&a["supported_color_modes"]).any(|m| COLOR_MODES.contains(&m)),
                "effects": texts(&a["effect_list"]).collect::<Vec<_>>(),
                "on": s["state"] == "on",
                "group": a["entity_id"].is_array(), // a group of lights: its members are listed too
            }))
        }).collect();
        out.sort_by_key(|l| (l["color"] == false, l["area"].to_string(), l["name"].to_string().to_lowercase()));
        Ok(out)
    }

    /// Home Assistant remembers lights as a scene.
    fn remember(&self, place: &str, lights: &[String]) -> Result<(), String> {
        self.service("scene/create", json!({"scene_id": scene(place), "snapshot_entities": lights}))
    }

    fn restore(&self, place: &str) -> Result<(), String> {
        self.service("scene/turn_on", json!({"entity_id": format!("scene.{}", scene(place)), "transition": 2}))
    }

    fn set(&self, lights: &[String], look: &Look, effect: Option<&str>, stop: bool) -> Result<(), String> {
        if stop {
            self.service("light/turn_on", json!({"entity_id": lights, "effect": "off"}))?;
        }
        if effect.is_none() && look.level <= 0.0 {
            return self.service("light/turn_off", json!({"entity_id": lights, "transition": look.seconds}));
        }
        self.service("light/turn_on", match effect {
            Some(effect) => json!({"entity_id": lights, "effect": effect}),
            None => json!({"entity_id": lights, "rgb_color": look.color, "brightness": look.level.round_ties_even().clamp(1.0, 255.0) as u8, "transition": look.seconds}),
        })
    }

    fn off(&self, light: &str) -> Result<bool, String> {
        Ok(self.get(&format!("/api/states/{light}"))?["state"] == "off")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_cleaned_or_refused() {
        assert_eq!(clean_url(" homeassistant.local:8123/lovelace ").unwrap(), "http://homeassistant.local:8123");
        assert_eq!(clean_url("https://ha.example/").unwrap(), "https://ha.example");
        for bad in ["", "ftp://x", "http://", "http://user@evil", "file:///c:/"] {
            assert!(clean_url(bad).is_err(), "{bad}");
        }
        assert_eq!(encode("http://127.0.0.1:1/"), "http%3A%2F%2F127.0.0.1%3A1%2F");
    }
}
