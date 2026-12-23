//! The game's values in Home Assistant, for those who said yes: the integration PS Export Bridge there makes
//! sensors of them, and of what the PC says about itself. Sent with the sign-in the lights use, and to nobody else.
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};
use vice_lights_core::game::{Game, JASON, LUCIA};
use vice_lights_core::progress::Progress;

use crate::audio::Switch;
use crate::config::Store;
use crate::ha::Account;
use crate::machine::Machine;

/// What only drifts, such as the speed, is sent this often; a new wanted level or the like at once.
const DRIFT: Duration = Duration::from_secs(5);
const AT_ONCE: Duration = Duration::from_secs(1);
/// Something is said at least this often: the integration takes 45 seconds without a word as the end.
const SILENCE: Duration = Duration::from_secs(10);
/// After an error.
const AGAIN: Duration = Duration::from_secs(30);

/// The game as this copy knows it. None: it does not run, or another copy has it.
/// The inner one is None while the game loads.
pub type Now = Option<(Option<Game>, Progress)>;

/// Whether the user said yes.
pub fn allowed(data: &Value) -> bool {
    data["ha"]["values"] == "on"
}

/// The values of this moment, and those of them that do not wait. One the game does not give is left out.
fn live(g: &Game) -> (Map<String, Value>, Value) {
    let mut out = Map::new();
    let mut add = |name: &str, value: Option<Value>| {
        if let Some(value) = value {
            out.insert(format!("gta6_{name}"), value);
        }
    };
    let known = |v: i64| (v >= 0).then(|| json!(v));
    let health = (g.health >= 0 && g.max_health > 0).then(|| (g.health * 100 / g.max_health).clamp(0, 100));
    let who = match g.character {
        JASON => Some("jason"),
        LUCIA => Some("lucia"),
        1.. => Some("other"),
        _ => None,
    };
    add("wanted", known(g.wanted));
    add("health", health.map(Value::from));
    add("character", who.map(Value::from));
    add("cash", known(g.cash));
    add("speed", Some(if g.vehicle { g.speed.max(0) } else { 0 }.into()));
    add("engine", known(g.engine).filter(|_| g.vehicle));
    add("height", known(g.height).filter(|_| g.vehicle));
    add("rain", known(g.rain));
    add("snow", known(g.snow));
    // In steps of ten minutes: each one is a line in Home Assistant's history
    add("time", (0..24).contains(&g.hour).then(|| format!("{:02}:{}0", g.hour, g.minute.clamp(0, 59) / 10).into()));
    add("in_vehicle", Some(g.vehicle.into()));
    add("swimming", Some(g.swim.into()));
    add("parachute", Some(g.chute.into()));
    add("on_fire", Some(g.fire.into()));
    add("dead", Some((g.health == 0).into()));
    (out, json!([g.paused, g.wanted, who, g.vehicle, g.swim, g.chute, g.fire, g.health == 0]))
}

/// What was sent last.
struct Sent {
    at: Instant,
    urgent: Value,
    live: Map<String, Value>,
    progress: Progress,
}

pub struct Share {
    switch: Arc<Switch>,
    thread: Option<JoinHandle<()>>,
}

impl Share {
    /// `note` is for the log.
    pub fn start(store: Arc<Store>, account: Arc<Account>, now: Box<dyn Fn() -> Now + Send>, note: Box<dyn Fn(String) + Send>) -> Self {
        let switch = Arc::new(Switch::default());
        let s = switch.clone();
        let thread = std::thread::Builder::new().name("vice-lights-share".into()).spawn(move || run(&s, &store, &account, &now, &note)).ok();
        Self { switch, thread }
    }

    /// Says goodbye and ends, without waiting for it.
    pub fn end(&self) {
        self.switch.stop();
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        self.end();
        let _ = self.thread.take().map(JoinHandle::join);
    }
}

fn run(switch: &Switch, store: &Store, account: &Account, now: &dyn Fn() -> Now, note: &dyn Fn(String)) {
    let mut sent: Option<Sent> = None;
    let mut machine = None;
    let mut problem = String::new();
    loop {
        let stopped = switch.stopped();
        let yes = !stopped && allowed(&store.get()) && account.signed_in();
        let done = match yes.then(now).flatten() {
            // Without a goodbye where the last word did not arrive: the end must not wait for it
            None => sent.take().filter(|_| problem.is_empty()).map(|_| account.share(&json!({"state": "closed"}))),
            Some((None, _)) => None,
            // A loading screen has a figure of its own, with nothing in its purse
            Some((Some(game), _)) if game.black || game.switching => None,
            Some((Some(game), progress)) => {
                let (live, urgent) = live(&game);
                let due = sent.as_ref().is_none_or(|s| {
                    let wait = if s.urgent != urgent { AT_ONCE } else if s.live != live || s.progress != progress { DRIFT } else { SILENCE };
                    s.at.elapsed() >= wait
                });
                due.then(|| {
                    let figures: Map<String, Value> = progress.iter().map(|(name, v)| (format!("gta6_{name}"), ((v * 100.0).round() / 100.0).into())).collect();
                    let pc = machine.get_or_insert_with(Machine::open).values();
                    let said = account.share(&json!({"state": if game.paused { "paused" } else { "playing" }, "progress": figures, "live": live, "machine": pc}));
                    sent = Some(Sent { at: Instant::now(), urgent, live, progress });
                    said
                })
            }
        };
        if stopped {
            return;
        }
        let rest = match done {
            Some(Err(why)) => {
                if why != problem {
                    note(format!("the values do not reach Home Assistant: {why}"));
                    problem = why;
                }
                AGAIN
            }
            done => {
                if done.is_some() && !std::mem::take(&mut problem).is_empty() {
                    note("the values reach Home Assistant again".into());
                }
                Duration::from_millis(250)
            }
        };
        switch.rest(rest);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_the_game_says_is_told() {
        let (all, _) = live(&Game { wanted: 2, health: 150, max_health: 200, character: LUCIA, vehicle: true, speed: 88, engine: 70, height: 1, minute: 47, ..Game::NOON });
        for (name, value) in [("wanted", json!(2)), ("health", json!(75)), ("character", json!("lucia")), ("speed", json!(88)), ("time", json!("12:40")), ("dead", json!(false))] {
            assert_eq!(all[&format!("gta6_{name}")], value, "{name}");
        }
        let (some, urgent) = live(&Game { hour: -1, rain: -1, ..Game::NONE });
        assert!(["health", "character", "cash", "engine", "height", "rain", "time"].iter().all(|n| !some.contains_key(&format!("gta6_{n}"))), "{some:?}");
        assert_ne!(urgent, live(&Game { wanted: 1, ..Game::NONE }).1);
        assert_eq!(urgent, live(&Game { speed: 5, cash: 3, ..Game::NONE }).1);
    }
}
