//! The mod's effects for the demo page. The page writes what the game says, the screen and the sound into
//! `Demo`'s memory, calls `frame` twenty times a second and reads what every light shows.
//!
//! The colours are the mod's: this only calls `vice_lights_core`. The lamps get them as `engine/src/room.rs`
//! sends them, which cannot run in a browser: one command at a time, at most nine a second, flashes first.
use std::cell::RefCell;

use vice_lights_core::effects::{Grid, Led, Leds, Look, Looks};
use vice_lights_core::game::{Game, JASON, LUCIA};
use vice_lights_core::settings::Settings;
use vice_lights_core::show::Show;
use vice_lights_core::sound::{Levels, WINDOW};

const LIGHTS: usize = 512;
const COLUMNS: usize = 16;
const ROWS: usize = 9;
/// As `MAX_PER_SECOND` in room.rs; every place of the page has one lamp.
const PAUSE: f64 = 1.0 / 9.0;

fn differs(new: &Look, old: Option<&Look>) -> bool {
    let Some(old) = old else { return true };
    new.color.iter().zip(old.color).any(|(a, b)| a.abs_diff(b) > 10) || (new.level - old.level).abs() > (old.level * 0.08).max(5.0)
}

/// A lamp on its way from one colour to the next, in linear light.
#[derive(Clone, Copy, Default)]
struct Lamp {
    from: [f64; 3],
    to: [f64; 3],
    since: f64,
    takes: f64,
}

impl Lamp {
    fn at(&self, now: f64) -> [f64; 3] {
        let k = if self.takes > 0.0 { ((now - self.since) / self.takes).clamp(0.0, 1.0) } else { 1.0 };
        std::array::from_fn(|i| self.from[i] + (self.to[i] - self.from[i]) * k)
    }

    fn go(&mut self, look: Option<&Look>, now: f64) {
        let from = self.at(now);
        let to = look.map_or([0.0; 3], |l| {
            let top = l.color.into_iter().max().unwrap_or(0).max(1);
            l.color.map(|c| (f64::from(c) / f64::from(top)).powf(2.2) * (l.level / 255.0).powf(1.8))
        });
        *self = Self { from, to, since: now, takes: look.map_or(0.4, |l| l.seconds).max(0.07) };
    }
}

/// What `Hand` in room.rs does, for a bridge that always answers.
#[derive(Default)]
struct Room {
    lamps: [Lamp; 4],
    sent: [Option<Look>; 4],
    sent_at: [f64; 4],
    flashes: [Option<(Look, f64)>; 4],
    glare: [f64; 4],
    clock: f64,
    free_at: f64,
}

impl Room {
    fn want(&mut self, looks: Option<Looks>, now: f64) {
        let want = looks.map_or([None; 4], |l| [l.sky, l.left, l.right, l.floor]);
        for (flash, look) in self.flashes.iter_mut().zip(want) {
            if let Some(look) = look.filter(|l| l.flash) {
                *flash = Some((look, flash.map_or(now, |f| f.1)));
            }
        }
        self.clock = self.clock.max(now - 0.05);
        while self.clock < now {
            self.clock += 0.02;
            if self.clock >= self.free_at {
                self.step(&want, self.clock);
            }
        }
    }

    /// One thing per call, the quickest first.
    fn step(&mut self, want: &[Option<Look>; 4], now: f64) {
        if let Some(i) = (0..4).find(|&i| want[i].is_none() && self.sent[i].is_some()) {
            self.sent[i] = None;
            self.lamps[i].go(None, now);
            self.free_at = now + 0.2;
            return;
        }
        let mut hurry = [None; 4];
        for i in 0..4 {
            if let Some((look, since)) = self.flashes[i] {
                if now - since < 0.9 && self.sent[i].is_none_or(|s| !s.flash) {
                    hurry[i] = Some(look);
                } else {
                    self.flashes[i] = None;
                }
            }
        }
        let rushing = hurry.iter().any(Option::is_some);
        let due = (0..4).filter(|&i| hurry[i].is_some() || !(rushing || now < self.glare[i])).filter_map(|i| Some((i, hurry[i].or(want[i])?))).filter(|(i, look)| differs(look, self.sent[*i].as_ref()));
        let Some((i, look)) = due.min_by(|a, b| a.1.seconds.total_cmp(&b.1.seconds).then(self.sent_at[a.0].total_cmp(&self.sent_at[b.0]))) else { return };
        self.lamps[i].go(Some(&look), now);
        self.sent[i] = Some(look);
        self.sent_at[i] = now;
        if look.flash {
            self.glare[i] = now + 0.3;
            self.flashes[i] = None;
        }
        self.free_at = now + PAUSE;
    }
}

/// What the page reads and writes. The order of the fields is known to it, see `view` in index.html.
#[repr(C)]
struct Shared {
    /// x, y and device of every light; and afterwards red, green, blue of each, linear, 0 to 1.
    lights: [[f32; 3]; LIGHTS],
    lamps: [[f32; 3]; 4],
    sound: [[f32; WINDOW]; 2],
    /// hour, minute, wanted, health, vehicle, speed, radio, rain, wind, swim, under, blast, cash, shots, switching, character, fire
    game: [i32; 17],
    screen: [u8; ROWS * COLUMNS * 3],
    /// A setting and its value, or the name of the effect.
    text: [u8; 128],
}

struct Demo {
    show: Show,
    fx: Settings,
    leds: Leds,
    levels: Levels,
    room: Room,
    shared: Box<Shared>,
}

thread_local! {
    static DEMO: RefCell<Demo> = RefCell::new(Demo {
        show: Show::trial(), fx: Settings::default(), leds: Leds::new(vec![]), levels: Levels::default(), room: Room::default(),
        shared: Box::new(Shared { lights: [[0.0; 3]; LIGHTS], lamps: [[0.0; 3]; 4], sound: [[0.0; WINDOW]; 2], game: [0; 17], screen: [0; ROWS * COLUMNS * 3], text: [0; 128] }),
    });
}

fn with<T>(f: impl FnOnce(&mut Demo) -> T) -> T {
    DEMO.with_borrow_mut(f)
}

#[unsafe(no_mangle)]
pub extern "C" fn shared() -> *mut u8 {
    with(|d| (&raw mut *d.shared).cast())
}

/// The first `count` of `lights` say where the lights are.
#[unsafe(no_mangle)]
pub extern "C" fn place(count: usize) {
    with(|d| d.leds = Leds::new(d.shared.lights[..count.min(LIGHTS)].iter().map(|l| Led { x: l[0].into(), y: l[1].into(), device: l[2] as usize }).collect()));
}

/// The settings as the mod brings them.
#[unsafe(no_mangle)]
pub extern "C" fn defaults() {
    with(|d| d.fx = Settings::default());
}

/// `text` holds a setting's name and its value right behind it.
#[unsafe(no_mangle)]
pub extern "C" fn set(name: usize, value: usize) -> bool {
    with(|d| {
        let text = |from: usize, to: usize| d.shared.text.get(from..to).and_then(|t| std::str::from_utf8(t).ok()).unwrap_or_default();
        d.fx.set(text(0, name), text(name, name + value))
    })
}

/// `sound` holds the next piece of what is heard.
#[unsafe(no_mangle)]
pub extern "C" fn feed(rate: f64, now: f64) {
    with(|d| {
        let side = |s: usize| d.shared.sound[s].map(f64::from);
        let (left, right) = (side(0), side(1));
        d.levels.feed(&left, &right, rate, now, d.fx.calm);
    });
}

/// One frame of everything. The length of the effect's name, which is in `text`; 256 more while lightning or
/// another flash begins on the ceiling.
#[unsafe(no_mangle)]
pub extern "C" fn frame(now: f64) -> usize {
    with(|d| {
        let g = d.shared.game;
        let n = |i: usize| i64::from(g[i]);
        let on = |i: usize| g[i] != 0;
        let game = Game {
            hour: n(0), minute: n(1), wanted: n(2), health: n(3), vehicle: on(4), speed: n(5), radio: n(6), rain: n(7), wind: n(8), swim: on(9),
            under: on(10), blast: on(11), cash: n(12), shots: n(13), switching: on(14), character: if on(15) { JASON } else { LUCIA }, fire: on(16), ..Game::NOON
        };
        let screen: Grid = d.shared.screen.chunks(COLUMNS * 3).map(|row| row.chunks(3).map(|p| [p[0], p[1], p[2]]).collect()).collect();
        let frame = d.show.frame(now, Some(&game), &d.fx, &d.leds, Some(&d.levels), Some(&screen));
        for (light, c) in d.shared.lights.iter_mut().zip(&frame.colors) {
            *light = std::array::from_fn(|i| f32::from(c[i]) / 255.0 * f32::from(c[3]) / 255.0);
        }
        let flash = frame.looks.and_then(|l| l.sky).is_some_and(|l| l.flash);
        d.room.want(frame.looks, now);
        d.shared.lamps = std::array::from_fn(|i| d.room.lamps[i].at(now).map(|v| v as f32));
        let name = &frame.name.as_bytes()[..frame.name.len().min(128)];
        d.shared.text[..name.len()].copy_from_slice(name);
        name.len() + if flash { 256 } else { 0 }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs `seconds` of a game through it and returns every colour the lamps had.
    fn play(change: impl Fn(&mut Shared), from: f64, seconds: f64) -> Vec<[[f32; 3]; 4]> {
        with(|d| change(&mut d.shared));
        (0..(seconds * 20.0) as usize).map(|i| {
            frame(from + i as f64 / 20.0);
            with(|d| d.shared.lamps)
        }).collect()
    }

    #[test]
    fn the_police_take_turns_and_a_lamp_gets_nine_commands_a_second_at_most() {
        with(|d| {
            d.shared.lights[..2].copy_from_slice(&[[0.0, 0.5, 0.0], [1.0, 0.5, 0.0]]);
            d.shared.game = [23, 0, 0, 100, 1, 60, 0, 0, 0, 0, 0, 0, 100, 0, 0, 0, 0];
        });
        place(2);
        play(|_| (), 1000.0, 2.0);
        let seen = play(|s| s.game[2] = 5, 1002.0, 6.0);
        let red = |c: [f32; 3]| c[0] > 0.3 && c[2] < 0.1;
        let blue = |c: [f32; 3]| c[2] > 0.3 && c[0] < 0.1;
        assert!(seen.iter().any(|l| red(l[1]) && blue(l[2])) && seen.iter().any(|l| blue(l[1]) && red(l[2])));
        assert!(with(|d| d.shared.lights[..2].iter().any(|l| l.iter().any(|v| *v > 0.0))));
        // time stands still for the bridge while it is busy
        let mut room = Room::default();
        let look = |r| Look { color: [r, 0, 0], level: 255.0, seconds: 0.1, fire: false, flash: false };
        let mut changes = 0;
        for i in 0..200 {
            let l = Some(look(if i % 2 == 0 { 255 } else { 0 }));
            let before = room.sent_at;
            room.want(Some(Looks { sky: l, left: l, right: l, floor: l }), 1.0 + f64::from(i) / 20.0);
            changes += room.sent_at.iter().zip(before).filter(|(a, b)| **a != *b).count();
        }
        assert!((60..=91).contains(&changes), "{changes} commands in ten seconds");
    }
}
