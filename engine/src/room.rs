//! The lights of the room: what they are to show goes to them in good order, without flooding a bridge, and
//! what they were before comes back. How a light is reached is a `Bridge`'s business; only one is used at a time.
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::Value;
use vice_lights_core::effects::{Look, Looks};

use crate::audio::Switch;
use crate::config::{PLACES, Store, texts};
use crate::ha::Account;
use crate::hue::Hue;
use crate::lock;

/// Light commands per second; a Hue bridge takes about 10.
const MAX_PER_SECOND: f64 = 9.0;
/// No news from the game for this long (loading screens): keep the last look.
pub const HOLD_SECONDS: f64 = 20.0;

/// A way to the lights of a room.
pub trait Bridge: Send + Sync {
    /// What the names of its lights begin with.
    fn prefix(&self) -> &'static str;
    /// The file that says which places are not put back yet.
    fn marker(&self) -> &'static str;
    /// Whether it is set up.
    fn ready(&self) -> bool;
    /// Every light, the ones with colour first.
    fn lights(&self) -> Result<Vec<Value>, String>;
    /// Remembers what these lights are like, under the name of a place.
    fn remember(&self, place: &str, lights: &[String]) -> Result<(), String>;
    fn restore(&self, place: &str) -> Result<(), String>;
    /// Drops what is remembered: it cannot be put back any more.
    fn drop_remembered(&self) {}
    /// A level of 0 is off. `effect`: one the lamps play by themselves, instead of the colour. `stop`: they play one now.
    fn set(&self, lights: &[String], look: &Look, effect: Option<&str>, stop: bool) -> Result<(), String>;
    fn off(&self, light: &str) -> Result<bool, String>;

    /// Show which light this is: a colour for a moment, then as it was.
    fn blink(&self, light: &str) -> Result<(), String> {
        let lights = [light.to_string()];
        self.remember("test", &lights)?;
        self.set(&lights, &Look { color: [255, 60, 160], level: 255.0, seconds: 0.0, fire: false, flash: true }, None, false)?;
        std::thread::sleep(Duration::from_millis(1200));
        self.restore("test")
    }
}

/// The way the user chose: "ha" or "hue". Without a choice, the one that is set up.
pub fn source(data: &Value) -> &'static str {
    let set = |part: &str, keys: &[&str]| keys.iter().any(|k| data[part][*k].as_str().is_some_and(|v| !v.is_empty()));
    match data["room_source"].as_str() {
        Some("hue") => "hue",
        Some("ha") => "ha",
        _ if !set("ha", &["token", "refresh_token"]) && set("hue", &["key"]) => "hue",
        _ => "ha",
    }
}

pub fn chosen(store: &Arc<Store>, account: &Arc<Account>) -> Arc<dyn Bridge> {
    if source(&store.get()) == "hue" { Arc::new(Hue::new(store.clone())) } else { account.clone() }
}

/// Whether the eye would notice: small steps are saved for the moments that need the bridge.
fn differs(new: &Look, old: Option<&Look>) -> bool {
    let Some(old) = old.filter(|old| old.fire == new.fire) else { return true };
    if new.fire {
        return false; // the lamp plays it by itself
    }
    new.color.iter().zip(old.color).any(|(a, b)| a.abs_diff(b) > 10) || (new.level - old.level).abs() > (old.level * 0.08).max(5.0)
}

fn place(looks: &Looks, name: &str) -> Option<Look> {
    match name {
        "sky" => looks.sky,
        "left" => looks.left,
        "right" => looks.right,
        _ => looks.floor,
    }
}

#[derive(Default)]
struct Shared {
    switch: Switch,
    want: Mutex<Option<Looks>>,
    /// The latest flash for each of `PLACES` that was not sent yet, and when it was wanted.
    flashes: Mutex<[Option<(Look, Instant)>; 4]>,
    status: Mutex<String>,
}

/// Sends looks on a thread of its own; a slow network never holds up the PC's lights. Before it touches a
/// place it has Home Assistant remember that place's lights, and puts them back when the place is no longer
/// wanted or this ends.
pub struct Room {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Room {
    /// `taken` is called once, before the first light is touched.
    pub fn start(bridge: Arc<dyn Bridge>, store: Arc<Store>, taken: Box<dyn FnOnce() + Send>) -> Self {
        let shared = Arc::new(Shared::default());
        let s = shared.clone();
        let thread = std::thread::spawn(move || {
            // The user may have chosen the other way since a run that ended badly
            for other in ways(&store).into_iter().filter(|b| b.marker() != bridge.marker()) {
                Hand::new(other, store.clone()).recover(&|| s.switch.stopped());
            }
            let mut hand = Hand::new(bridge, store);
            hand.taken = Some(taken);
            hand.run(&s);
        });
        Self { shared, thread: Some(thread) }
    }

    /// None: the room gets its own light back.
    pub fn want(&self, looks: Option<Looks>) {
        for (name, flash) in PLACES.iter().zip(lock(&self.shared.flashes).iter_mut()) {
            if let Some(look) = looks.and_then(|l| place(&l, name)).filter(|l| l.flash) {
                let since = flash.map_or(Instant::now(), |f| f.1);
                *flash = Some((look, since));
            }
        }
        *lock(&self.shared.want) = looks;
    }

    pub fn status(&self) -> String {
        lock(&self.shared.status).clone()
    }
}

impl Room {
    /// Has every light put back, without waiting for it.
    pub fn end(&self) {
        self.shared.switch.stop();
    }

    /// Puts every light back and waits until that is done.
    pub fn close(&mut self) {
        self.end();
        let _ = self.thread.take().map(JoinHandle::join);
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        self.close();
    }
}

/// Every way to the lights of a room.
fn ways(store: &Arc<Store>) -> [Arc<dyn Bridge>; 2] {
    [Arc::new(Account::new(store.clone())), Arc::new(Hue::new(store.clone()))]
}

/// Whether the last run ended without putting the room's lights back.
pub fn left_behind(store: &Store) -> bool {
    ["room-active", "room-active-hue"].iter().any(|m| store.folder.join(m).is_file())
}

/// Puts them back now, whichever way they were touched.
pub fn recover(store: Arc<Store>) {
    for bridge in ways(&store) {
        Hand::new(bridge, store.clone()).recover(&|| false);
    }
}

/// Which places are not put back yet, should we end before they are.
fn note(store: &Store, bridge: &dyn Bridge, held: &BTreeSet<&'static str>) {
    let file = store.folder.join(bridge.marker());
    if held.is_empty() {
        let _ = std::fs::remove_file(file);
    } else {
        let _ = std::fs::create_dir_all(&store.folder);
        let _ = std::fs::write(file, held.iter().copied().collect::<Vec<_>>().join("\n"));
    }
}

struct Hand {
    bridge: Arc<dyn Bridge>,
    store: Arc<Store>,
    sent: HashMap<&'static str, Look>,
    /// When a place last got a look: nobody waits forever while music plays.
    sent_at: HashMap<&'static str, f64>,
    held: BTreeSet<&'static str>,
    /// Lights somebody switched off in the meantime stay off until the next game.
    away: BTreeSet<String>,
    /// Light to the name of its own fire effect, where it has one.
    fire: HashMap<String, String>,
    /// Until when a flash is left to be seen.
    glare: HashMap<&'static str, f64>,
    taken: Option<Box<dyn FnOnce() + Send>>,
}

impl Hand {
    fn new(bridge: Arc<dyn Bridge>, store: Arc<Store>) -> Self {
        Self { bridge, store, sent: HashMap::new(), sent_at: HashMap::new(), held: BTreeSet::new(), away: BTreeSet::new(), fire: HashMap::new(), glare: HashMap::new(), taken: None }
    }

    fn all(&self, place: &str) -> Vec<String> {
        // Lights of the other way keep their place, but only one way is used
        texts(&self.store.get()["roles"][place]).filter(|l| l.starts_with(self.bridge.prefix())).map(str::to_owned).collect()
    }

    fn mark(&self) {
        note(&self.store, &*self.bridge, &self.held);
    }

    fn take(&mut self, place: &'static str) -> Result<(), String> {
        if let Some(taken) = self.taken.take() {
            taken();
        }
        self.bridge.remember(place, &self.all(place))?;
        self.held.insert(place);
        self.mark();
        Ok(())
    }

    fn release(&mut self, place: &'static str) -> Result<(), String> {
        let done = self.bridge.restore(place);
        self.held.remove(place);
        self.sent.remove(place);
        self.mark();
        done
    }

    fn recover(&mut self, stopped: &dyn Fn() -> bool) {
        if !self.bridge.ready() {
            // Signed out since: nobody can put these back, and trying would only hold up everything after it
            self.bridge.drop_remembered();
            return self.mark();
        }
        let text = std::fs::read_to_string(self.store.folder.join(self.bridge.marker())).unwrap_or_default();
        self.held = PLACES.into_iter().filter(|p| text.split_whitespace().any(|t| t == *p)).collect();
        let failed: Vec<_> = self.held.clone().into_iter().filter(|p| stopped() || self.release(p).is_err()).collect();
        self.held.extend(failed); // the marker keeps them for the next start
        self.mark();
        self.held.clear();
    }

    /// Puts every place back at once: a game that ends leaves little time. Each is noted when it is done, so that
    /// nobody does it again, and the next start does what is left.
    fn let_go(&mut self) {
        let left = Mutex::new(self.held.clone());
        let (store, bridge, left) = (&*self.store, &*self.bridge, &left);
        std::thread::scope(|s| {
            for p in &self.held {
                s.spawn(move || {
                    if bridge.restore(p).is_ok() {
                        let mut left = lock(left);
                        left.remove(p);
                        note(store, bridge, &left);
                    }
                });
            }
        });
        self.held.clear();
    }

    fn learn_effects(&mut self) {
        for light in self.bridge.lights().unwrap_or_default() {
            // A fire rather than a candle, whatever comes first in the lamp's list
            if let Some(fire) = ["fire", "fireplace", "candle"].iter().find_map(|f| texts(&light["effects"]).find(|e| e.eq_ignore_ascii_case(f))) {
                self.fire.insert(light["id"].as_str().unwrap_or_default().into(), fire.into());
            }
        }
    }

    /// One thing per call, the quickest first. The seconds to wait before the next.
    fn step(&mut self, want: Option<Looks>, flashes: &Mutex<[Option<(Look, Instant)>; 4]>, now: f64, status: &Mutex<String>) -> Result<f64, String> {
        for p in self.held.clone() {
            if want.is_none_or(|w| place(&w, p).is_none()) || self.all(p).is_empty() {
                self.release(p)?;
                return Ok(0.2);
            }
        }
        let Some(want) = want else {
            *lock(status) = "idle".into();
            return Ok(0.0);
        };
        // A flash is over before a busy bridge gets to it: it goes first, and is sent even a moment late.
        let mut hurry = [None; 4];
        for (i, flash) in lock(flashes).iter_mut().enumerate() {
            if let Some((look, since)) = *flash {
                let fresh = since.elapsed() < Duration::from_millis(900);
                if fresh && self.sent.get(PLACES[i]).is_none_or(|s| !s.flash) {
                    hurry[i] = Some(look);
                } else {
                    *flash = None;
                }
            }
        }
        let rushing = hurry.iter().any(Option::is_some);
        let due = PLACES.into_iter().zip(hurry).filter_map(|(p, flash)| {
            if flash.is_none() && (rushing || self.glare.get(p).is_some_and(|until| now < *until)) {
                return None;
            }
            let look = flash.or(place(&want, p))?;
            let lights: Vec<String> = self.all(p).into_iter().filter(|l| !self.away.contains(l)).collect();
            (!lights.is_empty() && differs(&look, self.sent.get(p))).then_some((p, look, lights))
        });
        // What is quick goes first; among equals the place that has waited longest.
        let waited = |p: &str| self.sent_at.get(p).copied().unwrap_or(0.0);
        let next = due.min_by(|a, b| a.1.seconds.total_cmp(&b.1.seconds).then(waited(a.0).total_cmp(&waited(b.0))));
        let Some((p, look, lights)) = next else { return Ok(0.0) };
        if !self.held.contains(p) {
            self.take(p)?;
        }
        let fire = if look.fire { lights.iter().map(|l| self.fire.get(l)).collect::<Option<Vec<_>>>().map(|f| f[0].clone()) } else { None };
        let bright = self.store.get()["effects"]["room_brightness"].as_f64().unwrap_or(100.0) / 100.0;
        let stop = fire.is_none() && self.sent.get(p).is_some_and(|s| s.fire);
        self.bridge.set(&lights, &Look { level: look.level * bright, ..look }, fire.as_deref(), stop)?;
        self.sent.insert(p, Look { fire: fire.is_some(), ..look });
        self.sent_at.insert(p, now);
        if look.flash {
            self.glare.insert(p, now + 0.3);
            lock(flashes)[PLACES.iter().position(|x| *x == p).unwrap_or(0)] = None;
        }
        *lock(status) = "on".into();
        Ok(lights.len() as f64 / MAX_PER_SECOND)
    }

    fn look_around(&mut self) -> Result<(), String> {
        // Those we switched off ourselves, for a black picture, were not switched off by somebody
        let lit = |p: &&&'static str| self.sent.get(**p).is_none_or(|look| look.level > 0.0);
        for light in self.held.iter().filter(lit).flat_map(|p| self.all(p)).collect::<BTreeSet<_>>() {
            if !self.away.contains(&light) && self.bridge.off(&light)? {
                self.away.insert(light);
            }
        }
        Ok(())
    }

    fn run(&mut self, s: &Shared) {
        let start = Instant::now();
        self.recover(&|| s.switch.stopped());
        if self.bridge.ready() && !s.switch.stopped() {
            self.learn_effects();
        }
        let (mut free_at, mut next_check) = (0.0, 10.0);
        while !s.switch.stopped() {
            s.switch.rest(Duration::from_millis(20));
            let now = start.elapsed().as_secs_f64();
            if now < free_at {
                continue;
            }
            if !self.bridge.ready() {
                *lock(&s.status) = "signed out".into();
                free_at = now + 1.0;
                continue;
            }
            let want = *lock(&s.want);
            let done = self.step(want, &s.flashes, now, &s.status).and_then(|pause| {
                if pause == 0.0 && !self.held.is_empty() && now > next_check {
                    next_check = now + 10.0;
                    self.look_around()?;
                }
                Ok(pause)
            });
            if self.held.is_empty() {
                self.away.clear();
            }
            match done {
                Ok(pause) => free_at = now + pause,
                Err(why) => {
                    *lock(&s.status) = why;
                    free_at = now + 3.0;
                }
            }
        }
        self.let_go();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_the_eye_notices_is_sent() {
        let look = Look { color: [100, 100, 100], level: 100.0, seconds: 1.0, fire: false, flash: false };
        assert!(differs(&look, None));
        assert!(!differs(&Look { level: 107.0, color: [110, 100, 100], ..look }, Some(&look)));
        assert!(differs(&Look { level: 109.0, ..look }, Some(&look)) && differs(&Look { color: [111, 100, 100], ..look }, Some(&look)));
        let fire = Look { fire: true, ..look };
        assert!(differs(&fire, Some(&look)) && !differs(&Look { level: 0.0, ..fire }, Some(&fire)));
    }
}
