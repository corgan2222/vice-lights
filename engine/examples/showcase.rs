//! Plays a film for tools/showcase through the real effects and the real control of the room, with a stand-in for
//! the lamps, and writes down what every light shows. Runs in real time, for the lamps take their turns.
//!
//! showcase <film.json> <out.json>, see tools/showcase/film.py
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use vice_lights_core::effects::{Grid, Led, Leds, Look};
use vice_lights_core::game::{Game, JASON, LUCIA};
use vice_lights_core::settings::Settings;
use vice_lights_core::show::Show;
use vice_lights_core::sound::{Levels, WINDOW};
use vice_lights_engine::config::{PLACES, Store};
use vice_lights_engine::lock;
use vice_lights_engine::room::{Bridge, Room};

struct Lamps {
    start: Instant,
    seen: Mutex<Vec<Value>>,
}

impl Bridge for Lamps {
    fn prefix(&self) -> &'static str {
        "light."
    }
    fn marker(&self) -> &'static str {
        "room-active-show"
    }
    fn ready(&self) -> bool {
        true
    }
    fn lights(&self) -> Result<Vec<Value>, String> {
        Ok(PLACES.iter().map(|p| json!({"id": format!("light.{p}"), "effects": []})).collect())
    }
    fn remember(&self, _: &str, _: &[String]) -> Result<(), String> {
        Ok(())
    }
    fn restore(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn set(&self, lights: &[String], look: &Look, _: Option<&str>, _: bool) -> Result<(), String> {
        let t = self.start.elapsed().as_secs_f64();
        for l in lights {
            lock(&self.seen).push(json!({"t": t, "place": l.trim_start_matches("light."), "color": look.color, "level": look.level, "seconds": look.seconds, "flash": look.flash}));
        }
        Ok(())
    }
    fn off(&self, _: &str) -> Result<bool, String> {
        Ok(false)
    }
}

fn game(v: &Value) -> Game {
    let mut g = Game { hour: 23, ..Game::NOON };
    for (name, v) in v.as_object().into_iter().flatten() {
        let (n, on) = (v.as_i64().unwrap_or(0), v == &Value::Bool(true));
        match name.as_str() {
            "hour" => g.hour = n,
            "minute" => g.minute = n,
            "wanted" => g.wanted = n,
            "health" => g.health = n,
            "vehicle" => g.vehicle = on,
            "speed" => g.speed = n,
            "radio" => g.radio = n,
            "rain" => g.rain = n,
            "wind" => g.wind = n,
            "swim" => g.swim = on,
            "under" => g.under = on,
            "fire" => g.fire = on,
            "blast" => g.blast = on,
            "shots" => g.shots = n,
            "cash" => g.cash = n,
            "interior" => g.interior = n,
            "switching" => g.switching = on,
            "character" => g.character = if v == "jason" { JASON } else { LUCIA },
            _ => panic!("the game has no {name}"),
        }
    }
    g
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let film: Value = serde_json::from_slice(&std::fs::read(&args[1]).unwrap()).unwrap();
    let folder = Path::new(&args[1]).parent().unwrap();
    let fps = film["fps"].as_f64().unwrap();
    let steps = film["steps"].as_array().unwrap(); // one for each frame: game, fx, watch
    let leds = Leds::new(film["leds"].as_array().unwrap().iter().map(|l| Led { x: l[1].as_f64().unwrap(), y: l[2].as_f64().unwrap(), device: l[0].as_u64().unwrap() as usize }).collect());
    // the screen of each frame, 16 by 9
    let grids = std::fs::read(folder.join(film["grids"].as_str().unwrap())).unwrap();
    let grid = |i: usize| -> Grid { grids[i * 432..][..432].chunks(48).map(|row| row.chunks(3).map(|p| [p[0], p[1], p[2]]).collect()).collect() };
    // 16 bit, two channels, 48000 a second, without a header
    let sound: Vec<f64> = std::fs::read(folder.join(film["sound"].as_str().unwrap())).unwrap().chunks(2).map(|b| f64::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0).collect();

    let home = folder.join("home");
    let _ = std::fs::remove_dir_all(&home);
    let store = Arc::new(Store::open(home, vec![]));
    store.update(&json!({"lights": PLACES.map(|p| format!("light.{p}")), "roles": PLACES.iter().map(|p| (p.to_string(), json!([format!("light.{p}")]))).collect::<serde_json::Map<_, _>>()})).unwrap();
    let start = Instant::now() + Duration::from_millis(600);
    let lamps = Arc::new(Lamps { start, seen: Mutex::default() });
    let mut room = Room::start(lamps.clone(), store, Box::new(|| ()));

    let (mut show, mut levels, mut heard, mut pc, mut bands) = (Show::trial(), Levels::default(), 0, vec![], vec![]);
    for (i, step) in steps.iter().enumerate() {
        let t = i as f64 / fps;
        std::thread::sleep((start + Duration::from_secs_f64(t)).saturating_duration_since(Instant::now()));
        let mut fx = Settings::default();
        for (name, v) in step["fx"].as_object().into_iter().flatten() {
            assert!(fx.set(name, v.as_str().unwrap()), "no setting {name}");
        }
        while heard as f64 / 48000.0 < t {
            let part = sound.get(heard * 2..(heard + WINDOW) * 2).unwrap_or_default();
            let side = |s: usize| (0..WINDOW).map(|k| part.get(k * 2 + s).copied().unwrap_or(0.0)).collect::<Vec<_>>();
            levels.feed(&side(0), &side(1), 48000.0, 1000.0 + heard as f64 / 48000.0, fx.calm);
            heard += WINDOW;
        }
        let (game, screen) = (game(&step["game"]), grid(i));
        let frame = show.frame(1000.0 + t, Some(&game), &fx, &leds, Some(&levels), Some(&screen));
        room.want(frame.looks);
        pc.push(json!({"name": frame.name, "colors": frame.colors.iter().map(|c| format!("{:02x}{:02x}{:02x}{:02x}", c[0], c[1], c[2], c[3])).collect::<String>()}));
        bands.push(levels.bands);
    }
    room.close();
    std::fs::write(&args[2], serde_json::to_vec(&json!({"pc": pc, "room": *lock(&lamps.seen), "bands": bands})).unwrap()).unwrap();
}
