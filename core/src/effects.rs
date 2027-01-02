//! A colour for each light of the PC, a look for each place in the room.
use std::collections::HashMap;
use std::f64::consts::PI;

use crate::game::{Game, JASON, LUCIA};
use crate::paint::{self, Paint};
use crate::settings::{Places, Settings};
use crate::sound::{BANDS, Levels};

/// Frames per second the lights are meant to run at.
pub const FPS: u32 = 20;
/// Losing this much health in one sample counts as a hit.
const HIT_FRACTION: f64 = 0.03;
/// Red/blue cycles per second on the PC at 6 stars; never 3 or more (seizure risk).
pub const POLICE_MAX_HZ: f64 = 2.0;

pub type Rgb = [u8; 3];
pub type Rgba = [u8; 4];
/// A picture of the screen, coarse: rows from top to bottom.
pub type Grid = Vec<Vec<Rgb>>;

pub(crate) const BLACK: Rgb = [0, 0, 0];
pub(crate) const RED: Rgb = [255, 0, 0];
pub(crate) const BLUE: Rgb = [0, 0, 255];
pub(crate) const GOLD: Rgb = [255, 170, 20];
pub(crate) const GREEN: Rgb = [0, 255, 60];
pub(crate) const AMBER: Rgb = [255, 110, 0];
/// The two characters' colours, and what anybody else gets.
const TEAL: Rgb = [0, 205, 215];
const PINK: Rgb = [255, 30, 130];
/// The least time between two flashes of different kinds, a hit, a shot or an explosion: never 3 or more in a
/// second (seizure risk).
const FLASH_GAP: f64 = 0.4;
/// So long after a shot police lights and heartbeat rest: the shots cover everything, and the two never flash
/// at the same time.
const SHOOTING: f64 = 0.5;
/// Faster fire than one shot in this time is one steady light instead of flashes.
const RAPID_FIRE: f64 = 0.4;
const STEADY: f64 = 0.6;
const MUZZLE: Rgb = [255, 225, 170];
/// How long the wallet must have been the player's before more in it is a gain.
const COUNTED_AFTER: f64 = 4.0;
/// How long the new character's colour shows, and the longest a change is shown on its way.
const ARRIVE_SECONDS: f64 = 2.5;
const SWITCH_SECONDS: f64 = 20.0;
/// Transparent: the device's own lighting shows through.
pub const CLEAR: Rgba = [0; 4];
/// Off the ground for this long is a jump and no bump, and it shows this long at most: a helicopter stays up.
const JUMP_AFTER: f64 = 0.7;
const JUMP_SECONDS: f64 = 5.0;
/// Metres above the ground from which a vehicle flies.
const HIGH: i64 = 50;
/// Percent of the engine below which it shows.
const WORN: i64 = 40;

/// Where a light sits on its device: x from 0 (left) to 1 (right), y from 0 (top) to 1 (bottom).
#[derive(Clone, Copy, Debug)]
pub struct Led {
    pub x: f64,
    pub y: f64,
    pub device: usize,
}

/// The lights of the PC. A new set needs a new `Leds`.
#[derive(Default)]
pub struct Leds {
    all: Vec<Led>,
    /// By device: whether its lights lie in rows above each other, like a keyboard. Those can show a picture.
    tall: Vec<bool>,
}

impl Leds {
    pub fn new(all: Vec<Led>) -> Self {
        let mut rows: HashMap<usize, Vec<String>> = HashMap::new();
        for led in &all {
            let (y, seen) = (format!("{:.1}", led.y), rows.entry(led.device).or_default());
            if !seen.contains(&y) {
                seen.push(y);
            }
        }
        let count = rows.keys().max().map_or(0, |d| d + 1);
        Self { all, tall: (0..count).map(|d| rows.get(&d).is_some_and(|r| r.len() >= 4)).collect() }
    }

    pub fn len(&self) -> usize {
        self.all.len()
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// The test pattern on the lights of one device, by the number `Led` has for it. All others are dark, and
    /// without a device every light is.
    pub fn check(&self, device: Option<usize>, t: f64) -> Vec<Rgba> {
        let mut colors = self.color(|led, _| if Some(led.device) == device { paint::check(led, t) } else { solid(BLACK) });
        paint::for_leds(&mut colors);
        colors
    }

    /// The average colour of the left and the right half, for a picture of what the PC's lights do. None where
    /// they keep their own.
    pub fn halves(&self, colors: &[Rgba]) -> [Option<Rgb>; 2] {
        [false, true].map(|right| {
            let part: Vec<&Rgba> = self.all.iter().zip(colors).filter(|(l, c)| (l.x >= 0.5) == right && c[3] > 0).map(|(_, c)| c).collect();
            let sum = |i: usize| part.iter().map(|c| f64::from(c[i]) * f64::from(c[3]) / 255.0).sum::<f64>();
            (!part.is_empty()).then(|| std::array::from_fn(|i| whole(sum(i) / part.len() as f64)))
        })
    }

    pub(crate) fn color(&self, mut f: impl FnMut(&Led, bool) -> Rgba) -> Vec<Rgba> {
        self.all.iter().map(|led| f(led, self.tall[led.device])).collect()
    }
}

/// Darker, by percent.
pub fn dim(colors: &mut [Rgba], percent: f64) {
    if percent < 100.0 {
        colors.iter_mut().for_each(|c| *c = see_through(mix(BLACK, [c[0], c[1], c[2]], percent / 100.0), c[3]));
    }
}

/// What a room light should show. `fire`: a lamp that has a fire effect of its own plays that.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub color: Rgb,
    /// 0 to 255
    pub level: f64,
    /// How long the change takes.
    pub seconds: f64,
    pub fire: bool,
    /// Over in a moment: it must be sent, and at once, however busy the bridge is.
    pub flash: bool,
}

fn look(color: Rgb, level: f64, seconds: f64) -> Option<Look> {
    Some(Look { color, level, seconds, fire: false, flash: false })
}

fn flash(color: Rgb) -> Option<Look> {
    Some(Look { color, level: 255.0, seconds: 0.0, fire: false, flash: true })
}

/// A look for each place in the room. A place without one is not ours right now and gets its own light back.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Looks {
    /// The ceiling.
    pub sky: Option<Look>,
    pub left: Option<Look>,
    pub right: Option<Look>,
    pub floor: Option<Look>,
}

impl Looks {
    fn all(l: Option<Look>) -> Self {
        Self { sky: l, left: l, right: l, floor: l }
    }

    /// Off, wherever something showed.
    pub(crate) fn black(mut self) -> Self {
        self.each().into_iter().flatten().for_each(|look| *look = Look { color: BLACK, level: 0.0, seconds: 0.3, fire: false, flash: false });
        self
    }

    fn each(&mut self) -> [&mut Option<Look>; 4] {
        [&mut self.sky, &mut self.left, &mut self.right, &mut self.floor]
    }

    fn dim(mut self, percent: f64) -> Self {
        self.each().into_iter().flatten().for_each(|look| look.level *= percent / 100.0);
        self
    }

    /// Lays `top` over this at some places. Where `top` has nothing to say, this stays.
    fn lay(&mut self, top: &Looks, at: Places) {
        let places = [(Places::SKY, &mut self.sky, top.sky), (Places::LAMPS, &mut self.left, top.left), (Places::LAMPS, &mut self.right, top.right), (Places::FLOOR, &mut self.floor, top.floor)];
        for (place, own, new) in places {
            if at.has(place) && new.is_some() {
                *own = new;
            }
        }
    }

    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Something of the game's world that shows right now.
struct Layer {
    at: Places,
    /// Where it plays unless the user chose otherwise: with plain colours the PC shows it at these places.
    home: Places,
    looks: Looks,
    paint: Paint,
}

pub(crate) fn whole(v: f64) -> u8 {
    v.round_ties_even() as u8 // `as` keeps it within 0 to 255
}

pub fn mix(a: Rgb, b: Rgb, k: f64) -> Rgb {
    std::array::from_fn(|i| whole(f64::from(a[i]) + (f64::from(b[i]) - f64::from(a[i])) * k))
}

pub(crate) fn solid([r, g, b]: Rgb) -> Rgba {
    [r, g, b, 255]
}

fn see_through([r, g, b]: Rgb, a: u8) -> Rgba {
    [r, g, b, a]
}

/// A colour of the rainbow at full strength, 0 to 1 and round again.
pub fn hue(h: f64) -> Rgb {
    let h = h.rem_euclid(1.0) * 6.0;
    let f = h - h.trunc();
    let (down, up) = (1.0 - f, 1.0 - (1.0 - f));
    let c = match h as u32 % 6 {
        0 => [1.0, up, 0.0],
        1 => [down, 1.0, 0.0],
        2 => [0.0, 1.0, up],
        3 => [0.0, down, 1.0],
        4 => [up, 0.0, 1.0],
        _ => [1.0, 0.0, down],
    };
    c.map(|v: f64| whole(255.0 * v))
}

pub(crate) fn wave(turns: f64) -> f64 {
    0.5 + 0.5 * turns.sin()
}

/// Hour, colour and brightness of the sky; the hours between are blended.
const DAY: [(f64, Rgb, f64); 11] = [
    (0.0, [10, 20, 110], 45.0), (5.0, [40, 30, 140], 55.0), (6.5, [255, 110, 60], 130.0), (8.0, [255, 200, 150], 190.0),
    (12.0, [200, 225, 255], 235.0), (17.0, [255, 205, 140], 205.0), (19.0, [255, 85, 40], 180.0), (20.0, [255, 25, 130], 150.0),
    (21.0, [120, 20, 210], 100.0), (22.5, [20, 20, 130], 55.0), (24.0, [10, 20, 110], 45.0),
];

pub fn sky(hour: f64) -> (Rgb, f64) {
    for w in DAY.windows(2) {
        let ((h0, c0, b0), (h1, c1, b1)) = (w[0], w[1]);
        if (h0..=h1).contains(&hour) {
            let k = (hour - h0) / (h1 - h0);
            return (mix(c0, c1, k), (b0 + (b1 - b0) * k).round_ties_even());
        }
    }
    (DAY[0].1, DAY[0].2)
}

/// What happens to the player, the same for the PC and the room: police, health, hits, escapes, death.
#[derive(Clone)]
pub struct Alerts {
    prev: Game,
    peak: i64,
    hit_at: f64,
    escaped_at: f64,
    dead_at: f64,
    cash_at: f64,
    money: Option<i64>,
    phase: f64,
    last_t: Option<f64>,
    dead: bool,
    low: bool,
    stars: i64,
    hit: bool,
    /// The same for the room: lamps need longer to show it.
    hit_room: bool,
    escaped: bool,
    got_cash: bool,
    /// When anything flashed last.
    flashed: f64,
    shot_at: f64,
    /// The last shot, whether it flashed or not.
    fired_at: f64,
    /// Rapid fire.
    firing: bool,
    shot: bool,
    /// How much the muzzle's light covers on the PC and how bright it is, both 0 to 1.
    muzzle: (f64, f64),
    /// The last shot was a moment ago.
    shooting: bool,
    shot_room: bool,
    blast_at: f64,
    blast: bool,
    who: i64,
    changed_at: f64,
    /// Until then the wallet may show more without a gain: it is somebody else's, or was not there yet.
    counted_from: f64,
    /// Since when the change is under way.
    switch_from: Option<f64>,
    switching: bool,
    arrived: bool,
    /// Since when the vehicle is off the ground.
    air_from: Option<f64>,
    /// For how long it has been a big jump.
    jump: Option<f64>,
}

impl Default for Alerts {
    fn default() -> Self {
        let never = f64::NEG_INFINITY;
        Self {
            prev: Game::NONE, peak: 0, hit_at: never, escaped_at: never, dead_at: never, cash_at: never, money: None,
            phase: 0.0, last_t: None, dead: false, low: false, stars: 0, hit: false, hit_room: false, escaped: false, got_cash: false,
            flashed: never, shot_at: never, fired_at: never, firing: false, shot: false, muzzle: (0.0, 0.0), shooting: false, shot_room: false, blast_at: never, blast: false, who: -1, changed_at: never, counted_from: never, switch_from: None, switching: false, arrived: false, air_from: None, jump: None,
        }
    }
}

impl Alerts {
    /// 0 to 1, None if health is unknown.
    fn health(&mut self, g: &Game) -> Option<f64> {
        if g.health < 0 {
            return None;
        }
        self.peak = self.peak.max(g.health);
        let full = if g.max_health > 0 { g.max_health } else { self.peak };
        (full > 0).then(|| (g.health as f64 / full as f64).clamp(0.0, 1.0))
    }

    /// The name of what is going on, for the status line. Call once a frame.
    pub fn update(&mut self, g: &Game, t: f64, fx: &Settings) -> String {
        let dt = self.last_t.map_or(0.0, |last| t - last);
        self.last_t = Some(t);
        let prev = self.prev;
        if g.character > 0 {
            if self.who > 0 && self.who != g.character {
                // Somebody else's health and money: neither a hit nor a gain
                (self.changed_at, self.peak, self.money) = (t, 0, None);
            }
            self.who = g.character;
        }
        let other = t - self.changed_at < 1.5;
        if g.black && t - self.changed_at < ARRIVE_SECONDS {
            self.changed_at = t; // it shows when the picture is back
        }
        let (before, ratio) = (self.health(&prev), self.health(g));
        if let (Some(before), Some(ratio)) = (before, ratio)
            && before - ratio >= HIT_FRACTION
            && t - self.hit_at > 0.8
            && !other
        {
            self.hit_at = t.max(self.flashed + FLASH_GAP); // at most one flash in 0.8 s, also under automatic fire
            self.flashed = self.hit_at;
        }
        if fx.blasts && g.blast && !prev.blast && t - self.blast_at > 0.8 {
            self.blast_at = t.max(self.flashed + FLASH_GAP);
            self.flashed = self.blast_at;
        }
        self.firing = self.firing && t - self.fired_at < RAPID_FIRE + 0.1;
        if fx.shots && g.shots > prev.shots {
            if t - self.fired_at < RAPID_FIRE {
                if !self.firing && t - self.shot_at > 0.1 {
                    self.flashed = t; // the light comes up once more, and then stays
                }
                self.firing = true;
            } else if t - self.flashed >= FLASH_GAP {
                (self.shot_at, self.flashed) = (t, t);
            }
            self.fired_at = t;
        }
        if prev.wanted > 0 && g.wanted == 0 && ratio.is_some_and(|r| r > 0.0) {
            self.escaped_at = t;
        }
        if ratio == Some(0.0) && self.health(&prev) != Some(0.0) {
            self.dead_at = t;
        }
        // The game counts nothing, or still the other one's, for a moment after loading and after a switch
        if g.switching || other || g.cash == 0 && (self.money != Some(0) || g.black) {
            self.counted_from = t + COUNTED_AFTER;
        }
        if g.cash >= 0 {
            if t >= self.counted_from && self.money.is_some_and(|had| g.cash > had) {
                self.cash_at = t;
            }
            self.money = Some(g.cash);
        }
        self.prev = *g;
        self.dead = fx.dead && ratio == Some(0.0);
        self.low = fx.low_health && ratio.is_some_and(|r| 0.0 < r && r < fx.low_health_percent / 100.0);
        self.stars = if fx.police { g.wanted } else { 0 };
        let flash = |on: bool, at: f64, seconds: f64| on && !fx.calm && (0.0..seconds).contains(&(t - at));
        (self.hit, self.hit_room) = (flash(fx.hit, self.hit_at, 0.5), flash(fx.hit, self.hit_at, 0.6));
        let steady = if self.firing { ((RAPID_FIRE + 0.1 - (t - self.fired_at)) / 0.1).clamp(0.0, 1.0) } else { 0.0 };
        let flare = (1.0 - (t - self.shot_at) / 0.2).max(0.0);
        self.muzzle = (flare.max(steady), if steady > 0.0 { STEADY + (1.0 - STEADY) * flare } else { 1.0 });
        self.shot = fx.shots && !fx.calm && self.muzzle.0 > 0.0;
        self.shooting = fx.shots && !fx.calm && t - self.fired_at < SHOOTING;
        self.shot_room = flash(fx.shots, self.shot_at, 0.3);
        self.blast = fx.blasts && (0.0..paint::BLAST_SECONDS).contains(&(t - self.blast_at));
        self.switch_from = g.switching.then(|| self.switch_from.unwrap_or(t));
        self.switching = fx.character && self.switch_from.is_some_and(|from| t - from < SWITCH_SECONDS);
        self.arrived = fx.character && !self.switching && t - self.changed_at < ARRIVE_SECONDS;
        // Not a bump, and not a helicopter that has taken off
        self.air_from = (g.vehicle && g.air).then(|| self.air_from.unwrap_or(t));
        self.jump = self.air_from.map(|from| t - from - JUMP_AFTER).filter(|since| fx.jump && (0.0..JUMP_SECONDS).contains(since));
        self.escaped = fx.escaped && t - self.escaped_at < 3.0;
        self.got_cash = fx.cash && t - self.cash_at < 1.5;
        if self.stars > 0 {
            // Accumulate phase so a star change alters speed without a jump.
            self.phase += dt * POLICE_MAX_HZ.min(0.8 + 0.2 * self.stars as f64) * if fx.calm { 0.4 } else { 1.0 };
        }
        match self {
            Self { dead: true, .. } => "dead".into(),
            Self { switching: true, .. } | Self { arrived: true, .. } => "character".into(),
            Self { hit: true, .. } => "hit".into(),
            Self { blast: true, .. } => "explosion".into(),
            Self { shot: true, .. } => "shot".into(),
            Self { stars: 1.., low, .. } => format!("police x{}{}", self.stars, if *low { " + low health" } else { "" }),
            Self { low: true, .. } => "low health".into(),
            Self { escaped: true, .. } => "escaped".into(),
            Self { got_cash: true, .. } => "money".into(),
            Self { jump: Some(_), .. } => "jump".into(),
            _ => "normal".into(),
        }
    }

    /// The colour of who is played now.
    fn color(&self) -> Rgb {
        match self.who {
            JASON => TEAL,
            LUCIA => PINK,
            _ => GOLD,
        }
    }

    /// How often the two characters' colours have circled around each other so far.
    fn turns(&self, t: f64, fx: &Settings) -> f64 {
        self.switch_from.map_or(0.0, |from| t - from) * if fx.calm { 0.15 } else { 0.35 }
    }

    /// A colour for each light of the PC. `base` is what shows when nothing happens.
    pub fn pc(&self, t: f64, leds: &Leds, fx: &Settings, base: Option<Vec<Rgba>>) -> Vec<Rgba> {
        let n = leds.len();
        let pc = |at: Places| at.has(Places::PC);
        // Something seen through, over what shows otherwise.
        let over = |f: &dyn Fn(&Led, bool) -> Rgba| {
            let mut base = base.iter().flatten();
            leds.color(|led, tall| {
                let top = f(led, tall);
                match base.next() {
                    None => top,
                    Some(&[r, g, b, _]) => solid(mix([r, g, b], [top[0], top[1], top[2]], f64::from(top[3]) / 255.0)),
                }
            })
        };
        if self.dead && pc(fx.dead_at) {
            return if fx.gradient { leds.color(|led, tall| paint::dead(led, tall, t - self.dead_at)) } else { vec![[120, 0, 0, 255]; n] };
        }
        if self.switching && pc(fx.character_at) {
            let turns = self.turns(t, fx);
            return leds.color(|led, tall| if fx.gradient { paint::switching(led, tall, turns, [TEAL, PINK]) } else { solid(mix(TEAL, PINK, wave(2.0 * PI * turns))) });
        }
        if self.arrived && pc(fx.character_at) {
            let (done, color) = ((t - self.changed_at) / ARRIVE_SECONDS, self.color());
            return over(&|led, tall| if fx.gradient { paint::arrived(led, tall, done, color) } else { see_through(color, (255.0 * (1.0 - done)) as u8) });
        }
        // Shots cover everything, only a hit after the last flash is newer
        if (self.shot || self.shooting) && pc(fx.shots_at) && !(self.hit && self.hit_at > self.shot_at) {
            let (cover, bright) = (if self.shot { self.muzzle.0 } else { 0.0 }, self.muzzle.1 * fx.shots_strength / 100.0);
            let under = Self { shot: false, shooting: false, stars: 0, low: false, ..self.clone() }.pc(t, leds, fx, base.clone());
            let mut under = under.into_iter();
            return leds.color(|led, tall| {
                let light = if fx.gradient { paint::shot(led, tall, bright) } else { mix(BLACK, MUZZLE, bright) };
                match under.next() {
                    Some([r, g, b, a]) if a > 0 => solid(mix([r, g, b], light, cover)),
                    _ => [light[0], light[1], light[2], whole(255.0 * cover)],
                }
            });
        }
        if self.hit && pc(fx.hit_at) {
            let since = t - self.hit_at;
            let left = (255.0 * (1.0 - since / 0.5)) as u8;
            return over(&|led, tall| if fx.gradient { paint::hit(led, tall, since) } else { see_through(AMBER, left) });
        }
        let low = self.low && pc(fx.low_health_at);
        let rate = if fx.calm { 0.5 } else { 1.1 };
        let beat = wave(2.0 * PI * rate * t);
        let pulse = [(60.0 + 195.0 * beat) as u8, 0, 0, 255];
        if self.stars > 0 && pc(fx.police_at) {
            let slow = wave(2.0 * PI * self.phase);
            let swap = self.phase % 1.0 >= 0.5;
            return leds.color(|led, _| {
                if low && 1.0 / 3.0 < led.x && led.x < 2.0 / 3.0 {
                    pulse // the centre shows health, the sides show police
                } else if fx.gradient {
                    paint::police(led, self.phase, if fx.calm { slow } else { f64::from(u8::from(swap)) })
                } else if fx.calm {
                    solid(mix(RED, BLUE, if led.x < 0.5 { slow } else { 1.0 - slow })) // a slow fade, no hard swap
                } else {
                    solid(if (led.x < 0.5) != swap { RED } else { BLUE })
                }
            });
        }
        if low {
            return if fx.gradient { leds.color(|led, tall| paint::heart(led, tall, beat)) } else { vec![pulse; n] };
        }
        if self.escaped && t - self.escaped_at < 1.5 && pc(fx.escaped_at) {
            let since = (t - self.escaped_at) / 1.5;
            return over(&|led, _| if fx.gradient { paint::escaped(led, since) } else { see_through(GREEN, (255.0 * (1.0 - since)) as u8) });
        }
        base.unwrap_or_else(|| vec![CLEAR; n])
    }
}

/// Whether it is worth listening: the radio is on in a vehicle, or the player is indoors.
pub fn sound_wanted(g: &Game, fx: &Settings) -> bool {
    fx.sound && fx.sound_at != Places::NONE && ((fx.sound_radio && g.radio_on()) || (fx.sound_indoors && g.interior > 0))
}

/// Whether the lights dance right now. Indoors only a steady bass counts: a shop's hum is not a club.
pub fn sound_on(g: &Game, fx: &Settings, levels: &Levels, t: f64) -> bool {
    if !sound_wanted(g, fx) {
        return false;
    }
    if fx.sound_radio && g.radio_on() { levels.music_for(t) > 0.3 } else { levels.music_for(t) > 3.0 && levels.thump > 0.3 }
}

fn station_hue(g: &Game) -> f64 {
    (g.radio % 360) as f64 / 360.0
}

/// The colour the equalizer starts from: the station's own, or one that wanders slowly in a club.
fn sound_hue(g: &Game, t: f64) -> f64 {
    if g.radio_on() { station_hue(g) } else { (t / 40.0) % 1.0 }
}

/// A graphic equalizer on each device: bass on the left, treble on the right. A device with rows, like a
/// keyboard, shows bars that rise from its bottom edge; a strip shows each band by its brightness.
pub fn pc_sound(levels: &Levels, leds: &Leds, g: &Game, t: f64) -> Vec<Rgba> {
    let h = sound_hue(g, t);
    leds.color(|led, tall| {
        let band = ((led.x * BANDS as f64) as usize).min(BANDS - 1);
        let level = levels.bands[band];
        let strength = match tall {
            true if (1.0 - led.y) * 0.9 < level => 1.0,
            true => 0.06,
            false => 0.12 + 0.88 * level,
        };
        solid(mix(BLACK, hue(h + band as f64 * 0.09), strength))
    })
}

/// Colour at full strength and brightness, 0 to 1, of a part of the screen.
fn vivid(cells: impl Iterator<Item = Rgb>) -> (Rgb, f64) {
    let (mut sum, mut n) = ([0u64; 3], 0u64);
    for c in cells {
        (0..3).for_each(|i| sum[i] += u64::from(c[i]));
        n += 1;
    }
    let c = sum.map(|s| s as f64 / n.max(1) as f64);
    let (top, grey) = (c[0].max(c[1]).max(c[2]), (c[0] + c[1] + c[2]) / 3.0);
    if top < 8.0 {
        return ([20, 20, 40], 0.0);
    }
    let strong = c.map(|v| (grey + (v - grey) * 1.5).max(0.0)); // a screen's average is paler than it looks
    let scale = 255.0 / strong[0].max(strong[1]).max(strong[2]);
    (strong.map(|v| whole(v * scale)), top / 255.0)
}

fn size(grid: &Grid) -> Option<(usize, usize)> {
    let columns = grid.first()?.len();
    (columns > 0 && grid.iter().all(|r| r.len() == columns)).then_some((grid.len(), columns))
}

/// The room as an ambilight: each place shows the edge of the screen it sits at.
fn screen_looks(grid: &Grid) -> Looks {
    let Some((rows, columns)) = size(grid) else { return Looks::default() };
    let (high, wide) = ((rows / 3).max(1), (columns / 3).max(1));
    let part = |r: std::ops::Range<usize>, c: std::ops::Range<usize>| {
        let (color, strength) = vivid(grid[r].iter().flat_map(|row| row[c.clone()].iter().copied()));
        look(color, 12.0 + 43.0 * (5.0 * strength).round_ties_even(), 0.4) // in steps: a still picture sends nothing
    };
    Looks {
        sky: part(0..high, 0..columns),
        floor: part(rows - high..rows, 0..columns),
        left: part(0..rows, 0..wide),
        right: part(0..rows, columns - wide..columns),
    }
}

/// The screen on the PC's lights: a device with rows, like a keyboard, shows the whole picture, a strip the
/// lower half of the screen from left to right.
pub fn pc_screen(grid: &Grid, leds: &Leds) -> Option<Vec<Rgba>> {
    let (rows, columns) = size(grid)?;
    let shade = |(color, strength): (Rgb, f64)| solid(mix(BLACK, color, strength));
    let strip: Vec<Rgba> = (0..columns).map(|x| shade(vivid(grid[rows / 2..].iter().map(|row| row[x])))).collect();
    Some(leds.color(|led, tall| {
        let x = ((led.x * columns as f64) as usize).min(columns - 1);
        if tall { shade(vivid([grid[((led.y * rows as f64) as usize).min(rows - 1)][x]].into_iter())) } else { strip[x] }
    }))
}

/// The room's colours on the PC's lights: the left lamp's colour on the left, the right one's on the right.
fn pc_base(looks: &Looks, leds: &Leds) -> Option<Vec<Rgba>> {
    let shade = |l: Look| mix(BLACK, l.color, l.level.min(255.0) / 255.0);
    let any = looks.left.or(looks.right).or(looks.floor).or(looks.sky)?;
    let (a, b) = (shade(looks.left.unwrap_or(any)), shade(looks.right.unwrap_or(any)));
    Some(leds.color(|led, _| solid(mix(a, b, led.x))))
}

/// Decides what each place in the room shows, and what the PC shows while nothing happens to the player.
pub struct Director {
    bolt_at: f64,
    next_bolt: f64,
    /// For the time between two bolts of lightning. Any number but 0.
    seed: u64,
    /// The shortest and the longest time between two, in seconds.
    pub bolts: (f64, f64),
}

impl Default for Director {
    fn default() -> Self {
        Self { bolt_at: f64::NEG_INFINITY, next_bolt: 0.0, seed: 0x9E37_79B9_7F4A_7C15, bolts: (9.0, 25.0) }
    }
}

impl Director {
    fn random(&mut self, low: f64, high: f64) -> f64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        low + (high - low) * ((self.seed >> 11) as f64 / (1u64 << 53) as f64)
    }

    /// The looks of the room, and the PC's lights where an effect of the world plays there. `levels` only while
    /// the lights dance. `base`: what the music or the screen shows on the PC.
    #[allow(clippy::too_many_arguments)]
    pub fn look(&mut self, alerts: &Alerts, g: &Game, t: f64, fx: &Settings, leds: &Leds, levels: Option<&Levels>, screen: Option<&Grid>, base: Option<Vec<Rgba>>) -> (Looks, Option<Vec<Rgba>>) {
        let world = self.world(alerts, g, t, fx);
        let events = events(alerts, g, t, fx);
        let mut room = Looks::default();
        for layer in world.iter().filter(|l| !l.paint.covers()) {
            room.lay(&layer.looks, layer.at);
        }
        if let Some(screen) = screen.filter(|_| fx.ambilight) {
            room.lay(&screen_looks(screen).dim(fx.ambilight_brightness), fx.ambilight_at);
        }
        if let Some(levels) = levels {
            room.lay(&sound(levels, g, t, fx), fx.sound_at);
        }
        // Whoever burns sees fire, whatever plays, and an explosion as well
        for layer in world.iter().filter(|l| l.paint.covers()) {
            room.lay(&layer.looks, layer.at);
        }
        for (looks, at) in &events {
            room.lay(looks, *at);
        }
        let flashed = |on: bool, at: f64| if on && !fx.calm { at } else { f64::NEG_INFINITY };
        let hit = flashed(fx.hit, alerts.hit_at).max(flashed(fx.shots, alerts.shot_at.max(alerts.fired_at)));
        if t - self.bolt_at.max(hit) < 1.2 {
            // Back quickly after a flash: a slow fade would wash it out
            room.each().into_iter().flatten().for_each(|l| l.seconds = l.seconds.min(0.4));
        }

        let own: Vec<&Layer> = world.iter().filter(|l| l.at.has(Places::PC)).collect();
        let pc = if let Some(base) = base {
            let (top, mut base) = (own.iter().filter(|l| matches!(l.paint, Paint::Damage(_) | Paint::Jump(_))).collect::<Vec<_>>(), base.into_iter());
            Some(leds.color(|led, tall| {
                let below = base.next().unwrap_or(CLEAR);
                if top.is_empty() { below } else { solid(top.iter().fold([below[0], below[1], below[2]], |below, l| l.paint.over(below, led, tall, t, 1.0))) }
            }))
        } else if fx.gradient {
            (!own.is_empty()).then(|| leds.color(|led, tall| solid(own.iter().fold(BLACK, |below, l| l.paint.over(below, led, tall, t, fx.normal_brightness / 100.0)))))
        } else {
            let mut view = Looks::default();
            own.iter().for_each(|l| view.lay(&l.looks, l.home));
            if !view.is_empty() {
                events.iter().for_each(|(looks, at)| view.lay(looks, if at.has(Places::PC) { Places::ROOM } else { Places::NONE }));
            }
            pc_base(&view, leds)
        };
        (room, pc)
    }

    /// The world around the player, from what is always there to what covers everything else.
    fn world(&mut self, alerts: &Alerts, g: &Game, t: f64, fx: &Settings) -> Vec<Layer> {
        let hour = g.hour.max(0) as f64 + g.minute.max(0) as f64 / 60.0;
        let (color, level) = sky(hour);
        let night = !(6.5..19.5).contains(&hour);
        let rain = if fx.rain { g.rain.clamp(0, 100) as f64 / 100.0 } else { 0.0 };
        let snow = if fx.rain { g.snow.clamp(0, 100) as f64 / 100.0 } else { 0.0 };
        // Measured in the game: about 2 on a usual day, 15 in a thunderstorm
        let wind = if fx.rain && g.interior <= 0 { ((g.wind as f64 - 5.0) / 10.0).clamp(0.0, 1.0) } else { 0.0 };
        let mut layers = vec![];
        let mut add = |on: bool, at: Places, home: Places, looks: Looks, paint: Paint| {
            if on {
                layers.push(Layer { at, home, looks: looks.dim(fx.normal_brightness), paint });
            }
        };
        let day = |color: Rgb, level: f64, floor: Option<Look>| Looks {
            sky: look(color, level, 3.0),
            left: look(mix(color, [255, 120, 180], 0.35), level * 0.8, 4.0),
            right: look(mix(color, [80, 210, 255], 0.35), level * 0.8, 4.0),
            floor,
        };
        let later = sky((hour + 2.0) % 24.0);
        add(fx.sky, fx.sky_at, Places::ROOM, day(color, level, look(color, level * 0.4, 3.0)), Paint::Sky { now: (color, level), later });
        let wet = (mix(color, [50, 80, 170], 0.8 * rain), level * (1.0 - 0.5 * rain));
        add(rain > 0.0, fx.rain_at, Places::ROOM, day(wet.0, wet.1, look(wet.0, wet.1 * 0.4, 3.0)), Paint::Rain(rain));
        // snow is bright, at night as well
        let white = (mix(color, [205, 225, 255], 0.8 * snow), level + (level.max(150.0) - level) * snow);
        add(snow > 0.0, fx.rain_at, Places::ROOM, day(white.0, white.1, look(white.0, white.1 * 0.4, 3.0)), Paint::Snow(snow));
        if wind > 0.0 {
            // A storm: the light sways, each place in its turn; every two seconds, for the lamps blend it themselves
            let (color, level) = if snow > 0.0 { white } else { wet };
            let mut gusts = day(color, level, look(color, level * 0.4, 3.0));
            for (i, look) in gusts.each().into_iter().flatten().enumerate() {
                look.level *= 1.0 - 0.5 * wind * wave((t / 2.0).trunc() * 1.9 + i as f64 * 1.6);
                look.seconds = 1.8;
            }
            add(true, fx.rain_at, Places::ROOM, gusts, Paint::Wind(wind));
        }
        let warm = [255, 170, 90]; // lamps instead of the sky
        add(fx.interior && g.interior > 0, fx.interior_at, Places::ROOM, day(warm, 130.0, look(warm, 60.0, 2.0)), Paint::Interior);
        let drift = (t / 6.0) as usize % 4; // a new shade every six seconds, blended by the lamp itself
        let pair = |a: f64, b: f64, level: f64| {
            let (left, right) = (look(hue(a), level, 4.0), look(hue(b), level, 4.0));
            Looks { left, right, sky: left, floor: right }
        };
        // pink on the left, cyan on the right
        add(fx.neon && night, fx.neon_at, Places::LAMPS, pair([0.90, 0.87, 0.83, 0.87][drift], [0.50, 0.53, 0.58, 0.53][drift], 170.0), Paint::Neon);
        // every station has its own pair of colours
        let (h, shade) = (station_hue(g), drift as f64 * 0.02);
        add(fx.radio && g.radio_on(), fx.radio_at, Places::LAMPS, pair(h + shade, h + 0.35 + shade, 190.0), Paint::Radio(h));
        // Blue all around, white clouds in the pattern. Only a vehicle in the air counts: under a boat the ground is deep
        let color = if night { [15, 60, 190] } else { [60, 160, 255] };
        let high = g.chute || (g.vehicle && g.air && g.height >= HIGH);
        add(fx.flying && high, fx.flying_at, Places::ROOM, day(color, if night { 110.0 } else { 220.0 }, look(color, 70.0, 3.0)), Paint::Flying { night });
        // teal, yellow, red at top speed; in steps, so that a steady pace sends nothing
        let k = (g.speed as f64 / fx.top_speed).clamp(0.0, 1.0);
        let step = (k * 12.0).round_ties_even() / 12.0;
        add(fx.speed && g.vehicle && g.speed >= 0, fx.speed_at, Places::FLOOR, Looks::all(look(hue(0.5 - 0.5 * step), 50.0 + 205.0 * step, 0.4)), Paint::Speed(k));
        if fx.lightning && !fx.calm && g.rain > 60 && g.interior <= 0 {
            if t >= self.next_bolt {
                self.bolt_at = if self.next_bolt > 0.0 { t } else { f64::NEG_INFINITY };
                self.next_bolt = t + self.random(self.bolts.0, self.bolts.1);
            }
            let since = t - self.bolt_at;
            if since < 0.5 {
                layers.push(Layer { at: fx.lightning_at, home: Places::SKY, looks: Looks::all(flash([235, 240, 255])), paint: Paint::Lightning(since) });
            }
        }
        let mut add = |on: bool, at: Places, looks: Looks, paint: Paint| {
            if on {
                layers.push(Layer { at, home: Places::ROOM, looks: looks.dim(fx.normal_brightness), paint });
            }
        };
        // time slows down
        let lamp = look(GOLD, 200.0, 0.4);
        add(fx.focus && g.focus, fx.focus_at, Looks { sky: look([90, 0, 255], 120.0, 0.4), floor: look([90, 0, 255], 80.0, 0.4), left: lamp, right: lamp }, Paint::Focus);
        // slow waves, darker and deeper below the surface
        let (base, top) = if g.under { ([0, 40, 255], 110.0) } else { ([0, 190, 220], 190.0) };
        let part = |i: f64| {
            let w = wave((t / 2.0).trunc() * 1.6 + i * 1.6);
            look(mix(base, [0, 255, 200], 0.35 * w), top * (0.5 + 0.5 * w), 2.0)
        };
        add(fx.water && (g.under || g.swim), fx.water_at, Looks { floor: part(0.0), left: part(1.0), right: part(2.0), sky: part(3.0) }, Paint::Water { base, deep: g.under });
        let mut always = |on: bool, at: Places, home: Places, looks: Looks, paint: Paint| {
            if on {
                layers.push(Layer { at, home, looks, paint });
            }
        };
        if g.vehicle && (0..WORN).contains(&g.engine) {
            // the last fifth breathes, in steps of a second and a half
            let gone = 1.0 - g.engine as f64 / WORN as f64;
            let level = if gone > 0.8 && (t / 1.5) as u64 % 2 == 0 { 90.0 } else { 190.0 };
            always(fx.damage, fx.damage_at, Places::FLOOR, Looks::all(look(paint::damage(gone), level, 1.4)), Paint::Damage(gone));
        }
        if let Some(since) = alerts.jump {
            let (rise, fade) = ([160, 215, 255], if fx.calm { 1.0 } else { 0.3 });
            always(true, fx.jump_at, Places::ROOM, Looks { floor: look([40, 110, 255], 60.0, fade), ..Looks::all(look(rise, 255.0, fade)) }, Paint::Jump(since));
        }
        let color = mix([255, 60, 0], [255, 150, 20], wave((t / 0.6).trunc() * 2.4));
        let flicker = Some(Look { color, level: 220.0, seconds: 0.5, fire: true, flash: false });
        always(fx.fire && g.fire, fx.fire_at, Places::ROOM, Looks { sky: look([255, 70, 0], 200.0, 0.4), floor: look([255, 30, 0], 200.0, 0.4), left: flicker, right: flicker }, Paint::Fire);
        let since = t - alerts.blast_at;
        let cool = (since / paint::BLAST_SECONDS * 4.0).trunc() / 4.0; // in steps, for the bridge
        let glow = match () {
            () if fx.calm => look([255, 90, 0], 150.0, 0.8),
            () if since < 0.25 => flash([255, 215, 150]),
            () => look(mix([255, 120, 20], [160, 15, 0], cool), 230.0 - 180.0 * cool, 0.4),
        };
        always(alerts.blast, fx.blasts_at, Places::ROOM, Looks::all(glow).dim(fx.blasts_strength), Paint::Blast { since, calm: fx.calm, strength: fx.blasts_strength / 100.0 });
        always(alerts.got_cash && alerts.stars == 0, fx.cash_at, Places::LAMPS.and(Places::FLOOR), Looks::all(look(GOLD, 255.0, 0.2)), Paint::Cash((t - alerts.cash_at) / 1.5));
        layers
    }
}

/// What happens to the player, for the room: from the least to the most important.
fn events(alerts: &Alerts, g: &Game, t: f64, fx: &Settings) -> Vec<(Looks, Places)> {
    let mut out = vec![];
    if !alerts.shooting && (alerts.stars > 0 || (fx.police && g.siren)) {
        out.push((police(alerts.stars, t, fx), fx.police_at));
    }
    if alerts.low && !alerts.shooting {
        // a heartbeat: the lamps beat, the rest of the room goes dark red
        let (every, on, fade) = if fx.calm { (2.4, 1.2, 1.0) } else { (1.2, 0.5, 0.3) };
        let lamp = look(RED, if t % every < on { 230.0 } else { 40.0 }, fade);
        let quiet = alerts.stars == 0;
        // without lamps the other places beat
        let rest = |level| if fx.low_health_at.has(Places::LAMPS) { look([120, 0, 0], level, 1.0) } else { lamp };
        out.push((Looks { left: lamp, right: lamp, sky: rest(50.0).filter(|_| quiet), floor: rest(60.0).filter(|_| quiet) }, fx.low_health_at));
    }
    let hit = alerts.hit_room && !(alerts.shot_room && alerts.shot_at > alerts.hit_at);
    if hit {
        out.push((Looks::all(flash(AMBER)), fx.hit_at));
    }
    if alerts.shot_room && !hit {
        out.push((Looks::all(flash(MUZZLE)).dim(fx.shots_strength), fx.shots_at));
    } else if alerts.shot && alerts.firing && !hit {
        // Rapid fire
        out.push((Looks::all(look(MUZZLE, 255.0 * STEADY, 0.3)).dim(fx.shots_strength), fx.shots_at));
    }
    if !hit && !alerts.shot_room && !alerts.shooting && alerts.got_cash && alerts.stars == 0 {
        out.push((Looks::all(look(GOLD, 255.0, 0.2)), fx.cash_at));
    }
    if alerts.escaped {
        // cops lost: a green wave from the floor to the ceiling
        let since = t - alerts.escaped_at;
        let part = |start: f64| look(GREEN, 220.0, 0.4).filter(|_| start <= since && since < start + 1.8);
        out.push((Looks { floor: part(0.0), left: part(0.5), right: part(0.5), sky: part(1.0) }, fx.escaped_at));
    }
    if alerts.switching {
        // the two colours circle around the room
        let turns = (alerts.turns(t, fx) * 8.0).trunc() / 8.0;
        let part = |at: f64| look(mix(TEAL, PINK, wave(2.0 * PI * (at - turns))), 200.0, 0.4);
        out.push((Looks { left: part(0.0), sky: part(0.25), right: part(0.5), floor: part(0.75) }, fx.character_at));
    } else if alerts.arrived {
        // and the new one's rises from the floor to the ceiling and sinks back into the world
        let (since, color) = (t - alerts.changed_at, alerts.color());
        let part = |start: f64| match () {
            () if since < start => look(color, 60.0, 0.2),
            () if since < start + 1.2 => look(color, 255.0, 0.3),
            () => look(color, 110.0, 0.8),
        };
        out.push((Looks { floor: part(0.0), left: part(0.3), right: part(0.3), sky: part(0.6) }, fx.character_at));
    }
    if alerts.dead {
        // WASTED: the room goes out, only the ceiling is left and sinks away
        let dark = look(RED, 1.0, 1.0);
        let sky = if t - alerts.dead_at > 2.5 { look([150, 0, 0], 20.0, 2.5) } else { look([150, 0, 0], 160.0, 0.2) };
        out.push((Looks { sky, left: dark, right: dark, floor: dark }, fx.dead_at));
    }
    out
}

/// The room as an equalizer: bass on the floor, the two stereo sides on the lamps, treble on the ceiling.
fn sound(levels: &Levels, g: &Game, t: f64, fx: &Settings) -> Looks {
    let h = sound_hue(g, t);
    let fade = if fx.calm { 0.6 } else { 0.1 };
    let step = |level: f64| 40.0 + 43.0 * (5.0 * level.min(1.0)).round_ties_even(); // six steps: small changes send nothing
    let b = &levels.bands;
    Looks {
        floor: look(hue(h), step(b[0].max(b[1])), fade),
        left: look(hue(h + 0.3), step(levels.left.max(b[3])), fade),
        right: look(hue(h + 0.6), step(levels.right.max(b[4])), fade),
        sky: look(hue(h + 0.45), step((b[5] + b[6] + b[7]) / 3.0) * 0.8, fade * 2.0),
    }
}

/// 1-2 stars: the two lamps; 3-4: the ceiling joins in; 5-6: the floor as well. Slower with few stars. A place
/// that would wait for one that takes no part shows it from the first star.
fn police(stars: i64, t: f64, fx: &Settings) -> Looks {
    let step = fx.police_seconds * if stars < 3 { 1.6 } else { 1.0 } * if fx.calm { 3.0 } else { 1.0 };
    let (a, b) = if (t / step) as i64 % 2 != 0 { (RED, BLUE) } else { (BLUE, RED) };
    let fade = if fx.calm { step * 0.8 } else { 0.0 };
    let soft = if fx.calm { fade } else { 0.1 };
    let at = fx.police_at;
    Looks {
        left: look(a, 255.0, fade),
        right: look(b, 255.0, fade),
        sky: look(b, 200.0, soft).filter(|_| stars >= 3 || !at.has(Places::LAMPS)),
        floor: look(a, 220.0, soft).filter(|_| stars >= 5 || !at.has(Places::LAMPS.and(Places::SKY))),
    }
}
