//! Measures the calls into the game one by one, for the menu's Debug page.
//!
//! Asking who the player is (PLAYER_PED_ID) took 17 to 27 ms on a runner where every other call takes a
//! hundredth of a millisecond. ViceHook runs the scripts of all its plugins from its own hook on that very
//! call, so whoever makes it first in a frame has their time put on his bill. A measurement shows it: the
//! same call a second time in the same tick, two other ways to the player's figure, the frames with and
//! without our calls, and what ViceHook itself says each of its plugins takes. It is kept, with the mods
//! that were loaded, to be read afterwards and laid beside others in ViceLights.exe.
use std::collections::VecDeque;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::vicehook::ViceHook;
use crate::vise::Host;

/// How long each part of a measurement that is kept lasts.
const LENGTH: Duration = Duration::from_secs(20);
/// How many of the last calls and frames the pictures show.
const SHOWN: usize = 120;
const PED_ID: &str = "PLAYER::PLAYER_PED_ID";

/// The parts of a measurement, one after the other: every call in every frame, then all but the one ViceHook
/// hangs on, then none at all. If the frames are the same in all three, the calls do not make the game stutter.
const PARTS: [&str; 3] = ["every call", "without PLAYER_PED_ID", "no call"];

#[derive(Clone, Copy)]
enum With {
    Nothing,
    /// The player's number.
    Player,
    /// The player's figure, and the same with more arguments behind it.
    Ped,
    PedAnd(usize),
}

struct Probe {
    /// As it is shown, and the game's function.
    name: &'static str,
    native: &'static str,
    hash: Option<u64>,
    with: With,
    /// Microseconds of the last calls, and of all calls of each part of the measurement that runs.
    shown: VecDeque<u32>,
    kept: [Vec<u32>; 3],
}

/// What the Debug page shows: for each call its name and the last, the usual and the longest time in
/// milliseconds, then the pictures, ViceHook's plugins with their usual and longest time in a frame, and a
/// word on the measurement.
#[derive(Clone, Default)]
pub struct Shown {
    pub calls: Vec<(&'static str, f32, f32, f32)>,
    pub chart: Vec<f32>,
    pub frames: Vec<f32>,
    pub plugins: Vec<(String, f32, f32)>,
    /// The part that runs, counted from 1, and the seconds it still takes.
    pub part: Option<(usize, u64)>,
    pub result: Vec<String>,
}

pub struct Bench {
    probes: Vec<Probe>,
    /// The time between the game's frames, in microseconds.
    frames: VecDeque<u32>,
    frames_kept: [Vec<u32>; 3],
    player: u64,
    ped: [u64; 2],
    /// Whether the other way led to the same figure.
    same_ped: Option<bool>,
    /// ViceHook's plugins: name, the sum and number of the usual times read, and the longest.
    plugins: Vec<(String, f32, u32, f32)>,
    looked: Instant,
    /// The part that runs, and since when.
    part: Option<(usize, Instant)>,
    /// How long each part lasts.
    length: Duration,
    result: Vec<String>,
}

/// The usual, the 99th of a hundred and the longest, in milliseconds.
fn summary(times: &[u32]) -> (f64, f64, f64) {
    if times.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    let mut sorted = times.to_vec();
    sorted.sort_unstable();
    let ms = |us: u32| f64::from(us) / 1000.0;
    (sorted.iter().map(|t| ms(*t)).sum::<f64>() / sorted.len() as f64, ms(sorted[(sorted.len() * 99 / 100).min(sorted.len() - 1)]), ms(sorted[sorted.len() - 1]))
}

fn times(all: &[u32]) -> Value {
    let (usual, most, longest) = summary(all);
    json!({"count": all.len(), "usual_ms": usual, "most_ms": most, "longest_ms": longest})
}

/// The mods the game has loaded, as the files in the runner's folders tell.
fn mods(runner: &Path) -> Value {
    let files = |folder: &str, ending: &str| -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(runner.join(folder)).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.to_lowercase().ends_with(ending)).collect();
        names.sort();
        names
    };
    json!({"plugins": files("plugins", ".asi"), "mods": files("mods", ".asi"), "scripts": files("scripts", ".luau")})
}

impl Bench {
    pub fn new(host: &Host) -> Self {
        // What the lights read of the player; the first one again, to see what it costs by itself; two other
        // ways to the player's figure; and two plain ones to compare
        let calls = [
            (PED_ID, PED_ID, With::Nothing), ("PLAYER_PED_ID, again", PED_ID, With::Nothing), ("PLAYER::PLAYER_ID", "PLAYER::PLAYER_ID", With::Nothing),
            ("PLAYER::GET_PLAYER_PED", "PLAYER::GET_PLAYER_PED", With::Player), ("PLAYER::GET_PLAYER_WANTED_LEVEL", "PLAYER::GET_PLAYER_WANTED_LEVEL", With::Ped),
            ("ENTITY::GET_ENTITY_HEALTH", "ENTITY::GET_ENTITY_HEALTH", With::Ped), ("PED::IS_PED_IN_ANY_VEHICLE", "PED::IS_PED_IN_ANY_VEHICLE", With::PedAnd(3)),
            ("CLOCK::GET_CLOCK_HOURS", "CLOCK::GET_CLOCK_HOURS", With::Nothing),
        ];
        let probes = calls.into_iter().map(|(name, native, with)| Probe { name, native, hash: host.native(native), with, shown: VecDeque::new(), kept: Default::default() }).collect();
        Self { probes, frames: VecDeque::new(), frames_kept: Default::default(), player: 0, ped: [0, 0], same_ped: None, plugins: vec![], looked: Instant::now(), part: None, length: LENGTH, result: vec![] }
    }

    pub fn running(&self) -> bool {
        self.part.is_some()
    }

    /// Begins a measurement that is kept.
    pub fn start(&mut self) {
        if self.running() {
            return; // Enter once more must not begin it anew
        }
        self.probes.iter_mut().for_each(|p| p.kept = Default::default());
        self.frames_kept = Default::default();
        self.plugins.clear();
        (self.part, self.result) = (Some((0, Instant::now())), vec![]);
    }

    /// One round, in one tick of the game: every call of the part that runs, once. `dt`: seconds since the
    /// tick before. `home` is where a finished measurement is kept, `runner` the game's folder.
    pub fn step(&mut self, host: &Host, hook: Option<&ViceHook>, dt: f64, home: &Path, runner: &Path) {
        let frame = (dt * 1_000_000.0).clamp(0.0, 4e9) as u32;
        self.frames.push_back(frame);
        self.frames.truncate_front(SHOWN);
        let part = self.part.map(|p| p.0);
        for probe in &mut self.probes {
            // outside a measurement every call is made, as in its first part
            if part == Some(2) || (part == Some(1) && probe.native == PED_ID) {
                continue;
            }
            let [a, b] = self.ped;
            let args: Vec<u64> = match probe.with {
                With::Nothing => vec![],
                With::Player => vec![self.player],
                With::Ped => vec![a, b],
                With::PedAnd(more) => [a, b].into_iter().chain(std::iter::repeat_n(0, more)).collect(),
            };
            let Some(hash) = probe.hash else { continue };
            let began = Instant::now();
            let answer = host.call(hash, &args);
            let took = began.elapsed().as_micros().min(u128::from(u32::MAX)) as u32;
            match (probe.native, answer) {
                (PED_ID, Ok(r)) => self.ped = [r[0], r[1]],
                ("PLAYER::PLAYER_ID", Ok(r)) => self.player = r[0],
                ("PLAYER::GET_PLAYER_PED", Ok(r)) if self.ped != [0, 0] => self.same_ped = Some([r[0], r[1]] == self.ped),
                _ => {}
            }
            probe.shown.push_back(took);
            probe.shown.truncate_front(SHOWN);
            if let Some(part) = part {
                probe.kept[part].push(took);
            }
        }
        // ViceHook's own count of what each plugin takes, once a second: it sums up over about that long
        if let Some(hook) = hook.filter(|_| self.looked.elapsed() > Duration::from_secs(1)) {
            self.looked = Instant::now();
            for (name, usual, most) in hook.plugins() {
                match self.plugins.iter_mut().find(|p| p.0 == name) {
                    Some(known) => (known.1, known.2, known.3) = (known.1 + usual, known.2 + 1, known.3.max(most)),
                    None => self.plugins.push((name, usual, 1, most)),
                }
            }
        }
        if let Some((part, since)) = self.part {
            self.frames_kept[part].push(frame);
            if since.elapsed() >= self.length {
                self.part = (part + 1 < PARTS.len()).then(|| (part + 1, Instant::now()));
                if self.part.is_none() {
                    self.result = self.keep(home, runner);
                }
            }
        }
    }

    /// Writes the finished measurement behind the earlier ones. What to tell the player.
    fn keep(&self, home: &Path, runner: &Path) -> Vec<String> {
        let parts: Vec<Value> = PARTS.iter().enumerate().map(|(i, name)| {
            let calls: Vec<Value> = self.probes.iter().filter(|p| !p.kept[i].is_empty()).map(|p| json!({"name": p.name, "times": times(&p.kept[i])})).collect();
            json!({"part": name, "frames": times(&self.frames_kept[i]), "calls": calls})
        }).collect();
        let plugins: Vec<Value> = self.plugins.iter().map(|(name, sum, n, most)| json!({"name": name, "usual_ms": sum / (*n).max(1) as f32, "longest_ms": most})).collect();
        let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_secs());
        let run = json!({"time": time, "version": env!("CARGO_PKG_VERSION"), "seconds_each": self.length.as_secs(), "parts": parts, "vicehook_plugins": plugins,
            "other_way_gives_same_player": self.same_ped, "loaded": mods(runner)});
        let file = home.join("bench.json");
        let mut all: Vec<Value> = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        all.push(run);
        let from = all.len().saturating_sub(40);
        let kept = std::fs::write(&file, format!("{:#}", Value::from(all[from..].to_vec()))).is_ok();
        let frames = |i: usize| summary(&self.frames_kept[i]);
        let ped = |i: usize| summary(&self.probes[i].kept[0]).0;
        vec![
            format!("Frames, usually/longest: {:.1}/{:.0}  {:.1}/{:.0}  {:.1}/{:.0} ms", frames(0).0, frames(0).2, frames(1).0, frames(1).2, frames(2).0, frames(2).2),
            format!("PLAYER_PED_ID {:.2} ms, again {:.3} ms", ped(0), ped(1)),
            if kept { "Kept. The settings show it under More.".into() } else { "It could not be kept.".into() },
        ]
    }

    pub fn shown(&self) -> Shown {
        let ms = |us: &u32| *us as f32 / 1000.0;
        let calls = self.probes.iter().filter(|p| p.hash.is_some()).map(|p| {
            let times: Vec<u32> = p.shown.iter().copied().collect();
            let (usual, _, longest) = summary(&times);
            (p.name, p.shown.back().map_or(0.0, ms), usual as f32, longest as f32)
        }).collect();
        let mut plugins: Vec<(String, f32, f32)> = self.plugins.iter().map(|(name, sum, n, most)| (name.clone(), sum / (*n).max(1) as f32, *most)).collect();
        plugins.sort_by(|a, b| b.2.total_cmp(&a.2));
        Shown {
            calls,
            chart: self.probes.first().map(|p| p.shown.iter().map(ms).collect()).unwrap_or_default(),
            frames: self.frames.iter().map(ms).collect(),
            plugins,
            part: self.part.map(|(part, since)| (part + 1, self.length.saturating_sub(since.elapsed()).as_secs() + 1)),
            result: self.result.clone(),
        }
    }
}

/// `VecDeque` keeps only its newest entries.
trait Newest {
    fn truncate_front(&mut self, keep: usize);
}

impl Newest for VecDeque<u32> {
    fn truncate_front(&mut self, keep: usize) {
        while self.len() > keep {
            self.pop_front();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_summed_up_and_the_loaded_mods_are_listed() {
        let all: Vec<u32> = (1..=100).map(|n| n * 1000).collect();
        assert_eq!(summary(&all), (50.5, 100.0, 100.0));
        assert_eq!(summary(&[]), (0.0, 0.0, 0.0));
        assert_eq!(times(&[2000, 4000]), json!({"count": 2, "usual_ms": 3.0, "most_ms": 4.0, "longest_ms": 4.0}));
        let runner = std::env::temp_dir().join(format!("vice-lights-bench-{}", std::process::id()));
        for (folder, file) in [("plugins", "ViceLights.asi"), ("plugins", "notes.txt"), ("mods", "HudMeters.ASI"), ("scripts", "completionist.luau")] {
            std::fs::create_dir_all(runner.join(folder)).unwrap();
            std::fs::write(runner.join(folder).join(file), "x").unwrap();
        }
        assert_eq!(mods(&runner), json!({"plugins": ["ViceLights.asi"], "mods": ["HudMeters.ASI"], "scripts": ["completionist.luau"]}));
        std::fs::remove_dir_all(runner).unwrap();
        // A whole measurement against a game that answers at once: three parts, the second without the call
        // ViceHook hangs on, the third without any
        let host = crate::read::tests::host();
        let home = std::env::temp_dir().join(format!("vice-lights-bench-home-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let mut bench = Bench::new(&host);
        bench.step(&host, None, 0.033, &home, &home);
        assert!(!bench.running() && bench.shown().calls.len() == 8 && bench.shown().part.is_none());
        (bench.length, bench.part) = (Duration::from_millis(40), Some((0, Instant::now())));
        while bench.running() {
            bench.step(&host, None, 0.033, &home, &home);
            std::thread::sleep(Duration::from_millis(4));
        }
        let kept: Value = serde_json::from_str(&std::fs::read_to_string(home.join("bench.json")).unwrap()).unwrap();
        let names = |part: usize| kept[0]["parts"][part]["calls"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!((names(0).len(), names(1).len(), names(2).len()), (8, 6, 0));
        assert!(!names(1).iter().any(|n| n.contains("PLAYER_PED_ID")) && kept[0]["parts"][2]["frames"]["count"].as_u64() > Some(3));
        assert_eq!((&kept[0]["other_way_gives_same_player"], bench.shown().result.len()), (&json!(true), 3));
        std::fs::remove_dir_all(home).unwrap();
        let mut newest: VecDeque<u32> = (0..10).collect();
        newest.truncate_front(3);
        assert_eq!(newest, [7, 8, 9]);
    }
}
