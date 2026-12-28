//! The effects show what they showed before: golden.txt was written by the first version of the mod, in Python.
//! VICE_LIGHTS_GOLDEN names another file of the same kind.
use vice_lights_core::effects::{Grid, Led, Leds, Look, Looks};
use vice_lights_core::settings::{Places, Settings, Value};
use vice_lights_core::{game::Game, picture, show::Show, sound::Levels, sound::WINDOW, tour};

fn game(text: &str) -> Option<Game> {
    let v: Vec<i64> = text.split(' ').map(|n| n.parse().ok()).collect::<Option<_>>()?;
    let [paused, wanted, health, max_health, hour, minute, rain, vehicle, speed, siren, radio, swim, under, fire, focus, interior, cash] = v[..] else {
        return None;
    };
    let on = |n| n == 1;
    Some(Game {
        paused: on(paused), wanted, health, max_health, hour, minute, rain, vehicle: on(vehicle), speed, siren: on(siren), radio,
        swim: on(swim), under: on(under), fire: on(fire), focus: on(focus), interior, cash, ..Game::NONE
    })
}

fn grid(k: i64) -> Option<Grid> {
    let cell = |r: i64, c: i64| match k % 5 {
        0 => [3, 3, 3],
        _ => [(r * 37 + c * 91 + k * 53) % 256, (r * 11 + c * 7 * k) % 256, (r * c * 5 + k * 101) % 256].map(|v| v as u8),
    };
    (k >= 0).then(|| (0..9).map(|r| (0..16).map(|c| cell(r, c)).collect()).collect())
}

fn look(text: &str) -> Look {
    let v: Vec<f64> = text.split(',').map(|n| n.parse().unwrap()).collect();
    Look { color: [v[0] as u8, v[1] as u8, v[2] as u8], level: v[3], seconds: v[4], fire: v[5] == 1.0, flash: false }
}

fn near(a: Option<Look>, b: Option<Look>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.color == b.color && a.fire == b.fire && (a.level - b.level).abs() < 1e-9 && (a.seconds - b.seconds).abs() < 1e-9,
        (a, b) => a.is_none() && b.is_none(),
    }
}

fn looks(text: &str) -> Option<Looks> {
    let mut out = Looks::default();
    for (place, l) in text.split(';').filter_map(|p| p.split_once(':')) {
        *match place {
            "sky" => &mut out.sky,
            "left" => &mut out.left,
            "right" => &mut out.right,
            _ => &mut out.floor,
        } = Some(look(l));
    }
    (text != "-").then_some(out)
}

#[test]
fn shows_what_the_first_version_showed() {
    let file = std::env::var("VICE_LIGHTS_GOLDEN").unwrap_or(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden.txt").into());
    let text = std::fs::read_to_string(file).unwrap();
    let mut lines = text.lines().peekable();
    let (mut leds, mut compared, mut scenes) = (Leds::default(), 0, 0);
    let (mut show, mut fx, mut i, mut play) = (Show::default(), Settings::default(), 0, "");
    while let Some(line) = lines.next() {
        let (kind, rest) = line.split_once(' ').unwrap();
        match kind {
            "T" => {
                let s = &tour::TOUR[scenes];
                let parts: Vec<&str> = rest.split('|').collect();
                assert_eq!((s.seconds, s.title, s.music), (parts[0].parse().unwrap(), parts[1], parts[2] == "1"));
                assert_eq!(Some(s.game), game(parts[3]), "{}", s.title);
                scenes += 1;
            }
            "L" => {
                leds = Leds::new(rest.split(' ').map(|l| {
                    let v: Vec<f64> = l.split(',').map(|n| n.parse().unwrap()).collect();
                    Led { x: v[0], y: v[1], device: v[2] as usize }
                }).collect());
            }
            "S" => {
                let (name, set) = rest.split_once('|').unwrap();
                // The Python version knew no shades
                (show, fx, i, play) = (Show::default(), Settings { gradient: false, ..Settings::default() }, 0, name);
                for (k, v) in set.split(' ').filter_map(|s| s.split_once('=')) {
                    let off = v == "False";
                    match k {
                        "ambient" if off => {}
                        "ambient" => {
                            // the world's effects on the PC as well
                            for at in [&mut fx.sky_at, &mut fx.neon_at, &mut fx.radio_at, &mut fx.speed_at, &mut fx.water_at, &mut fx.focus_at, &mut fx.fire_at,
                                &mut fx.rain_at, &mut fx.interior_at, &mut fx.cash_at] {
                                *at = at.and(Places::PC);
                            }
                        }
                        "sound_pc" | "sound_room" | "ambilight_pc" | "ambilight_room" => {
                            let at = if k.starts_with("sound") { &mut fx.sound_at } else { &mut fx.ambilight_at };
                            let left = if k.ends_with("_pc") { "sky, lamps, floor" } else if at.has(Places::PC) { "pc" } else { "" };
                            let both = off && k.ends_with("_pc") && !at.has(Places::ROOM);
                            if off {
                                assert!(Settings::default().set("sound_at", left));
                                *at = Value::read(if both { "" } else { left }).unwrap();
                            }
                        }
                        _ => assert!(fx.set(k, v), "{k}={v}"),
                    }
                }
            }
            "G" => {
                let v: Vec<&str> = rest.splitn(4, ' ').collect();
                let (game, screen) = (game(v[3]), grid(v[2].parse().unwrap()));
                for _ in 0..v[0].parse::<usize>().unwrap() {
                    let now = 1000.0 + i as f64 / 20.0;
                    let levels = if v[1] == "1" { Levels::synthetic(now) } else { Levels::default() };
                    let f = show.frame(now, game.as_ref(), &fx, &leds, Some(&levels), screen.as_ref());
                    if let Some(want) = lines.next_if(|l| l.starts_with(&format!("O {i} "))) {
                        let w: Vec<&str> = want.split('|').collect();
                        let at = format!("{play}, frame {i}, {game:?}, {fx:?}");
                        assert_eq!(f.name, w[1], "{at}");
                        assert!(w[0].ends_with(&format!(" {}{}", f.listen as u8, f.watch as u8)), "{at}: {}", w[0]);
                        let hex: String = f.colors.iter().flatten().map(|v| format!("{v:02x}")).collect();
                        assert_eq!(hex, w[3], "{at}");
                        let (a, b) = (f.looks, looks(w[2]));
                        assert_eq!(a.is_some(), b.is_some(), "{at}");
                        let (a, b) = (a.unwrap_or_default(), b.unwrap_or_default());
                        assert!(near(a.sky, b.sky) && near(a.left, b.left) && near(a.right, b.right) && near(a.floor, b.floor), "{at}\n{a:?}\n{b:?}");
                        compared += 1;
                    }
                    i += 1;
                }
            }
            "H" => {
                let rate: f64 = rest.parse().unwrap();
                let mut levels = Levels::default();
                for i in 0..60 {
                    let (now, calm) = (1000.0 + i as f64 / 20.0, i % 20 > 14);
                    if (25..33).contains(&i) {
                        levels.quiet(now);
                    } else {
                        let loud = if (40..50).contains(&i) || i > 57 { 0.0 } else { 0.02 + 0.01 * (i % 7) as f64 };
                        let tone = |hz: f64, n: f64, side: f64| (2.0 * std::f64::consts::PI * hz * n / rate + side).sin();
                        let side = |s: f64, k: f64| -> Vec<f64> {
                            (0..WINDOW).map(|n| k * loud * (tone(60.0 + 5.0 * i as f64, n as f64, 0.0) + 0.5 * tone(900.0 + 40.0 * i as f64, n as f64, s))).collect()
                        };
                        levels.feed(&side(0.0, 1.0), &side(1.0, 0.5), rate, now, calm);
                    }
                    let want: Vec<f64> = lines.next().unwrap()[2..].split(' ').map(|n| n.parse().unwrap()).collect();
                    let got = levels.bands.into_iter().chain([levels.left, levels.right, levels.thump, levels.music_for(now)]);
                    for (got, want) in got.zip(&want) {
                        assert!((got - want).abs() < 1e-9, "{rate} Hz, window {i}: {got} instead of {want}");
                    }
                    compared += 1;
                }
            }
            _ => panic!("a frame was not reached: {line}"),
        }
    }
    assert_eq!(scenes, tour::TOUR.len());
    assert!(compared > 500, "{compared}");
    println!("{compared} frames compared");
}

/// The pictures for the ambilight are slow: no edge of the screen, and so no lamp, changes much within a frame.
#[test]
fn no_test_picture_flashes() {
    let light = |cells: Vec<[u8; 3]>| cells.iter().flatten().map(|v| f64::from(*v)).sum::<f64>() / (cells.len() * 3 * 255) as f64;
    let edges = |grid: &Vec<Vec<[u8; 3]>>| {
        let column = |c: usize| light(grid.iter().map(|row| row[c]).collect());
        [light(grid[0].clone()), light(grid[picture::HEIGHT - 1].clone()), column(0), column(picture::WIDTH - 1), light(grid.concat())]
    };
    for name in picture::NAMES.into_iter().chain(["show"]) {
        let mut before: Option<[f64; 5]> = None;
        for frame in 0..30 * 70 {
            let (shown, grid) = picture::picture(name, f64::from(frame) / 30.0).unwrap();
            assert!(grid.len() == picture::HEIGHT && grid.iter().all(|row| row.len() == picture::WIDTH) && picture::NAMES.contains(&shown));
            let now = edges(&grid);
            if let Some(before) = before {
                let step = now.iter().zip(before).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
                assert!(step < 0.05, "{name} changes by {step:.3} within a frame, at {frame}");
            }
            before = Some(now);
        }
    }
    assert!(picture::picture("strobe", 0.0).is_none());
    assert_eq!((picture::picture("show", 1.0).unwrap().0, picture::picture("show", 9.0).unwrap().0), ("orbit", "sides"));
}

#[test]
fn the_tour_ends() {
    let length: f64 = tour::TOUR.iter().map(|s| s.seconds).sum();
    assert_eq!(tour::at(0.0).unwrap().title, "Midday");
    assert_eq!(tour::at(length - 0.1).unwrap().title, "WASTED");
    assert!(tour::at(length).is_none());
}

/// Counted on the frames themselves: how often one light changes between red and blue, at every number of stars.
#[test]
fn police_stays_below_three_flashes_a_second() {
    for (wanted, gradient) in (0..=6).flat_map(|w| [(w, true), (w, false)]) {
        for x in [0.0, 0.3, 0.45, 1.0] {
            let leds = Leds::new(vec![Led { x, y: 0.5, device: 0 }]);
            let fx = Settings { gradient, ..Settings::default() };
            let (mut show, mut last, mut swaps, mut turns, mut before, mut rising) = (Show::default(), false, 0, 0, 0, true);
            for i in 0..600 {
                let f = show.frame(i as f64 / 60.0, Some(&Game { wanted, ..Game::NOON }), &fx, &leds, None, None);
                let [r, _, b, _] = f.colors[0];
                let (blue, light) = (b > r, i32::from(r) + i32::from(b));
                swaps += i32::from(blue != last);
                if light != before {
                    turns += i32::from((light > before) != rising);
                    rising = light > before;
                }
                (last, before) = (blue, light);
            }
            // two swaps, or getting brighter and darker, are one flash
            assert!(swaps <= 2 * 10 * 2 + 1, "{wanted} stars: {swaps} swaps in 10 s");
            assert!(turns <= 2 * 10 * 3, "{wanted} stars at {x}: {turns} turns of the light in 10 s");
        }
    }
}

fn everywhere(fx: &mut Settings) {
    for effect in ["sky", "neon", "radio", "speed", "damage", "flying", "jump", "water", "focus", "fire", "rain", "lightning", "interior", "cash", "hit", "shots", "blasts", "character"] {
        assert!(fx.set(&format!("{effect}_at"), "pc, sky, lamps, floor"));
    }
}

fn keyboard() -> Leds {
    Leds::new((0..50).map(|i| Led { x: f64::from(i % 10) / 9.0, y: f64::from(i / 10) / 4.0, device: 0 }).collect())
}

#[test]
fn shades_give_many_colours_and_none_without() {
    let day = Game::NOON;
    for game in [Game { wanted: 3, ..day }, Game { health: 10, ..day }, Game { health: 0, ..day }, Game { hour: 20, ..day }, Game { hour: 23, ..day }, Game { swim: true, ..day },
        Game { fire: true, ..day }, Game { rain: 100, ..day }, Game { focus: true, ..day }, Game { interior: 4, ..day }, Game { vehicle: true, speed: 100, radio: 305, ..day }] {
        let count = |gradient| {
            let mut fx = Settings { gradient, sound: false, ..Settings::default() };
            everywhere(&mut fx);
            let mut show = Show::default();
            show.frame(0.0, Some(&Game::NOON), &fx, &keyboard(), None, None);
            show.frame(1.0, Some(&game), &fx, &keyboard(), None, None); // losing health flashes first
            let mut colors = show.frame(2.0, Some(&game), &fx, &keyboard(), None, None).colors;
            colors.sort();
            colors.dedup();
            colors.len()
        };
        assert!(count(true) > 4 && count(true) >= count(false), "{game:?}: {} {}", count(true), count(false));
    }
}

#[test]
fn each_brightness_has_its_own_part() {
    let level = |game: Game, set: &str, screen: Option<&Grid>| {
        let mut fx = Settings { ambilight: screen.is_some(), ..Settings::default() };
        everywhere(&mut fx);
        assert!(fx.set(set, "50"));
        let f = Show::default().frame(1.0, Some(&game), &fx, &keyboard(), None, screen);
        (f.looks.unwrap().left.unwrap().level, f.colors.iter().map(|c| u32::from(c[0]) + u32::from(c[1]) + u32::from(c[2])).sum::<u32>())
    };
    let grid = vec![vec![[200, 40, 40]; 16]; 9];
    let (quiet, police) = (Game::NOON, Game { wanted: 5, ..Game::NOON });
    let same = "low_health_percent"; // changes nothing here
    let (room, pc) = level(quiet, same, None);
    assert_eq!(level(quiet, "normal_brightness", None).0, room / 2.0);
    assert!(level(quiet, "normal_brightness", None).1 < pc * 6 / 10);
    assert_eq!(level(quiet, "pc_brightness", None).0, room); // only the PC
    assert!(level(quiet, "pc_brightness", None).1 < pc * 6 / 10);
    assert_eq!(level(police, "normal_brightness", None), level(police, same, None)); // events stay as they are
    let (room, pc) = level(quiet, same, Some(&grid));
    assert_eq!(level(quiet, "normal_brightness", Some(&grid)), (room, pc));
    assert_eq!(level(quiet, "ambilight_brightness", Some(&grid)).0, room / 2.0);
    assert!(level(quiet, "ambilight_brightness", Some(&grid)).1 < pc * 6 / 10);
}

/// Every effect that has a switch can be tried, and trying it changes what the lights show.
#[test]
fn every_effect_can_be_tried() {
    let effects = ["police", "low_health", "hit", "escaped", "dead", "cash", "shots", "blasts", "character", "sky", "neon", "radio", "speed", "damage", "flying", "jump", "water", "focus", "fire", "rain", "lightning",
        "interior", "sound", "sound_radio", "sound_indoors"];
    for effect in effects {
        let scenes = tour::trial(effect);
        let play = |on: bool| {
            let mut fx = Settings::default();
            assert!(fx.set(effect, "false"));
            if on {
                tour::trial_settings(effect, &mut fx);
            }
            let mut show = Show::trial();
            (0..400).map(|i| {
                let t = 1000.0 + f64::from(i) / 20.0;
                let s = tour::again(&scenes, t - 1000.0).unwrap();
                let levels = if s.music { Levels::synthetic(t) } else { Levels::default() };
                let f = show.frame(t, Some(&s.game), &fx, &keyboard(), Some(&levels), None);
                (f.looks, f.colors)
            }).collect::<Vec<_>>()
        };
        assert!(play(true) != play(false), "{effect}");
    }
    assert!(tour::trial("ambilight").is_empty() && tour::trial("calm").is_empty());
}

/// Every effect shows at the places chosen for it, and only there.
#[test]
fn effects_play_where_they_are_wanted() {
    let effects = ["police", "low_health", "hit", "escaped", "dead", "cash", "shots", "blasts", "character", "sky", "neon", "radio", "speed", "damage", "flying", "jump", "water", "focus", "fire", "rain", "lightning", "interior", "sound"];
    for effect in effects {
        for (name, only) in [("pc", 0), ("ceiling", 1), ("lamps", 2), ("floor", 3)] {
            let play = |on: bool| {
                let mut fx = Settings::default();
                for other in effects {
                    assert!(fx.set(other, "false"));
                }
                tour::trial_settings(if on { effect } else { "nothing" }, &mut fx);
                assert!(fx.set(&format!("{effect}_at"), name));
                let (scenes, mut show, mut seen) = (tour::trial(effect), Show::trial(), [false; 4]);
                for i in 0..260 {
                    let t = 1000.0 + f64::from(i) / 20.0;
                    let s = tour::again(&scenes, t - 1000.0).unwrap();
                    let levels = if s.music { Levels::synthetic(t) } else { Levels::default() };
                    let f = show.frame(t, Some(&s.game), &fx, &keyboard(), Some(&levels), None);
                    let l = f.looks.unwrap();
                    let now = [f.colors.iter().any(|c| c[3] > 0), l.sky.is_some(), l.left.is_some() && l.right.is_some(), l.floor.is_some()];
                    (0..4).for_each(|p| seen[p] |= now[p]);
                }
                seen
            };
            assert_eq!(play(true), std::array::from_fn(|p| p == only), "{effect} at {name}");
            assert_eq!(play(false), [false; 4], "{effect} off");
        }
    }
}

#[test]
fn a_hit_is_bright_at_once_and_the_room_is_told_to_hurry() {
    let mut show = Show::default();
    let fx = Settings::default();
    let night = Game { hour: 23, ..Game::NOON };
    show.frame(10.0, Some(&night), &fx, &keyboard(), None, None);
    let f = show.frame(10.05, Some(&Game { health: 70, ..night }), &fx, &keyboard(), None, None);
    assert!(f.colors.iter().all(|c| c[0] == 255 && c[3] == 255));
    assert!(f.looks.unwrap().left.unwrap().flash);
    let after = show.frame(10.9, Some(&Game { health: 70, ..night }), &fx, &keyboard(), None, None);
    let left = after.looks.unwrap().left.unwrap();
    assert!(!left.flash && left.seconds <= 0.4); // no slow fade that washes it out
}

#[test]
fn a_device_is_tested_by_itself() {
    let row = |device| (0..20).map(move |i| Led { x: f64::from(i) / 19.0, y: 0.5, device });
    let leds = Leds::new(row(0).chain(row(1)).collect());
    let brightest = |t| {
        let colors = leds.check(Some(1), t);
        assert!(colors[..20].iter().all(|c| *c == [0, 0, 0, 255]) && colors[20..].iter().all(|c| c[3] == 255));
        (0..20).max_by_key(|i| colors[20 + i][..3].iter().map(|v| u32::from(*v)).sum::<u32>()).unwrap()
    };
    assert!(leds.check(None, 1.0).iter().all(|c| *c == [0, 0, 0, 255]));
    assert!(brightest(0.3) < brightest(1.5) && brightest(1.5) < brightest(2.7)); // the white light runs along
}

/// Somebody shoots without a break, is hit and has explosions around: never three bright flashes in a second.
#[test]
fn a_shootout_does_not_strobe() {
    for wanted in [0, 5] {
        let (mut fx, mut show) = (Settings { police: false, ..Settings::default() }, Show::default());
        everywhere(&mut fx);
        let (mut starts, mut was) = (vec![], false);
        for i in 0..1200 {
            let t = f64::from(i) / 60.0;
            let game = Game { hour: 23, wanted, shots: i.into(), health: 100 - i64::from(i / 20 % 2) * 20, blast: i / 25 % 2 == 1, ..Game::NOON };
            let bright = show.frame(t, Some(&game), &fx, &keyboard(), None, None).looks.unwrap().left.unwrap().flash;
            if bright && !was {
                starts.push(t);
            }
            was = bright;
        }
        assert!(starts.len() > 10);
        assert!(starts.windows(3).all(|w| w[2] - w[0] > 0.6), "{starts:?}");
        assert!(starts.windows(4).all(|w| w[3] - w[0] > 1.0), "{starts:?}");
    }
}

/// How bright the PC (its light in the middle) and a lamp are, 60 times a second, when shots fall at these moments.
fn shoot(times: &[f64], seconds: f64, base: Game, fx: &Settings) -> Vec<(f64, f64)> {
    let mut show = Show::default();
    (0..(seconds * 60.0) as i32).map(|i| {
        let t = f64::from(i) / 60.0;
        let game = Game { shots: times.iter().filter(|x| **x <= t).count() as i64, ..base };
        let f = show.frame(t, Some(&game), fx, &keyboard(), None, None);
        let c = f.colors[24]; // the world is dark there
        (f64::from(c[1]) * f64::from(c[3]) / 255.0, f.looks.unwrap().left.map_or(0.0, |l| l.level))
    }).collect()
}

/// When the light goes up by a tenth of the full brightness or more, after it went down as much.
fn rises(light: &[f64]) -> Vec<f64> {
    let (mut out, mut low, mut high, mut up) = (vec![], light[0], light[0], false);
    for (i, &l) in light.iter().enumerate() {
        (low, high) = (low.min(l), high.max(l));
        if !up && l - low > 25.0 {
            (up, high) = (true, l);
            out.push(i as f64 / 60.0);
        } else if up && high - l > 25.0 {
            (up, low) = (false, l);
        }
    }
    out
}

fn only_shots() -> Settings {
    let mut fx = Settings { sound: false, normal_brightness: 5.0, ..Settings::default() };
    assert!(fx.set("shots_strength", "100"));
    fx
}

#[test]
fn single_shots_flash_each_and_rapid_fire_is_one_light() {
    let night = Game { hour: 23, ..Game::NOON };
    let single: Vec<f64> = (0..8).map(|i| 1.0 + f64::from(i) * 0.45).collect();
    let seen = shoot(&single, 5.0, night, &only_shots());
    for (times, place) in [(rises(&seen.iter().map(|s| s.0).collect::<Vec<_>>()), "PC"), (rises(&seen.iter().map(|s| s.1).collect::<Vec<_>>()), "room")] {
        assert_eq!(times.len(), 8, "{place}: {times:?}");
        assert!(times.iter().zip(&single).all(|(seen, shot)| (0.0..0.04).contains(&(seen - shot))), "{place}: {times:?}"); // at once
    }
    // With stars as well
    let seen = shoot(&single, 5.0, Game { wanted: 5, ..night }, &only_shots());
    assert_eq!(rises(&seen.iter().map(|s| s.0).collect::<Vec<_>>()).len(), 8);
    let rapid: Vec<f64> = (0..40).map(|i| 1.0 + f64::from(i) * 0.1).collect();
    let seen = shoot(&rapid, 7.0, night, &only_shots());
    for place in [seen.iter().map(|s| s.0).collect::<Vec<_>>(), seen.iter().map(|s| s.1).collect()] {
        assert!(rises(&place).len() <= 2, "{:?}", rises(&place));
        assert!(place[85..290].iter().all(|l| (l - place[100]).abs() < 2.0) && place[100] > 45.0, "{:?}", &place[70..80]); // steady
        assert!(place[360] < 30.0, "{}", place[360]); // and off soon after the last shot
    }
    // They cover the police: nothing red or blue on the PC and in the room while somebody shoots
    let mut fx = only_shots();
    assert!(fx.set("police_at", "pc, sky, lamps, floor"));
    let (mut show, mut seen) = (Show::default(), [0; 2]);
    for i in 0..400 {
        let t = f64::from(i) / 60.0;
        let game = Game { wanted: 5, health: 20, shots: rapid.iter().filter(|x| **x <= t).count() as i64, ..night };
        let f = show.frame(t, Some(&game), &fx, &keyboard(), None, None);
        let l = f.looks.unwrap();
        let police = |c: [u8; 3]| c == [255, 0, 0] || c == [0, 0, 255];
        let (pc, room) = (f.colors.iter().filter(|c| c[0].max(c[2]) > 20 && c[1] < c[0].max(c[2]) / 3).count(), [l.sky, l.left, l.right, l.floor].into_iter().flatten().filter(|l| police(l.color)).count());
        if (1.02..4.9).contains(&t) {
            assert_eq!((pc, room), (0, 0), "{t}");
        } else if !(1.0..5.5).contains(&t) {
            assert_eq!(room, 4, "{t}"); // and they are back
            seen[usize::from(t > 5.0)] += usize::from(pc > 5);
        }
    }
    assert!(seen.iter().all(|frames| *frames > 40), "{seen:?}");
}

/// Shots at any moments: never more than three flashes within a second.
#[test]
fn no_way_of_shooting_strobes() {
    let night = Game { hour: 23, ..Game::NOON };
    let mut seed = 7_u32;
    for round in 0..60_i64 {
        let mut t = 0.5;
        let times: Vec<f64> = std::iter::from_fn(|| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            t += [0.08, 0.2, 0.35, 0.39, 0.41, 0.6][if round < 12 { round as usize / 2 } else { (seed >> 16) as usize % 6 }];
            (t < 12.0).then_some(t)
        }).collect();
        let seen = shoot(&times, 13.0, Game { wanted: round % 2 * 5, ..night }, &only_shots());
        for place in [seen.iter().map(|s| s.0).collect::<Vec<_>>(), seen.iter().map(|s| s.1).collect()] {
            let rises = rises(&place);
            assert!(rises.windows(4).all(|w| w[3] - w[0] >= 1.0), "{round}: {rises:?}");
        }
    }
}

/// The strength counts for the PC and the room, and only for its own effect.
#[test]
fn shots_and_explosions_are_as_strong_as_chosen() {
    for (key, game) in [("shots_strength", Game { hour: 23, shots: 1, ..Game::NOON }), ("blasts_strength", Game { hour: 23, blast: true, ..Game::NOON })] {
        for gradient in [true, false] {
            let play = |key: &str, percent: &str| {
                let (mut fx, mut show) = (Settings { gradient, ..Settings::default() }, Show::default());
                everywhere(&mut fx);
                assert!(fx.set("shots_strength", "100") && fx.set(key, percent));
                show.frame(10.0, Some(&Game { shots: 0, blast: false, ..game }), &fx, &keyboard(), None, None);
                let f = show.frame(10.02, Some(&game), &fx, &keyboard(), None, None);
                (f.looks.unwrap().left.unwrap().level, f.colors.iter().map(|c| u32::from(c[0]) * u32::from(c[3])).sum::<u32>())
            };
            let (full, weak) = (play(key, "100"), play(key, "20"));
            assert!(weak.0 < full.0 * 0.5 && weak.1 < full.1, "{key} {gradient}: {weak:?} {full:?}");
            let other = if key == "shots_strength" { "blasts_strength" } else { "shots_strength" };
            assert_eq!(play(other, "20"), full, "{key} {gradient}");
        }
    }
}

#[test]
fn a_black_picture_puts_everything_out() {
    let (fx, mut show) = (Settings::default(), Show::default());
    let on = Game { wanted: 3, ..Game::NOON };
    let f = show.frame(1.0, Some(&Game { black: true, ..on }), &fx, &keyboard(), None, None);
    let l = f.looks.unwrap();
    assert!([l.sky, l.left, l.right, l.floor].into_iter().flatten().all(|l| l.level == 0.0 && !l.flash) && l.sky.is_some());
    assert!(f.colors.iter().all(|c| *c == [0, 0, 0, 255]));
    let f = show.frame(1.1, Some(&on), &fx, &keyboard(), None, None);
    assert!(f.looks.unwrap().left.unwrap().level > 100.0 && f.colors.iter().any(|c| c[0] > 0));
}

/// The other one has less health and more money: that is neither a hit nor a gain. Their colour waits for the picture.
#[test]
fn a_change_of_character_is_no_hit() {
    use vice_lights_core::game::{JASON, LUCIA};
    let (fx, mut show) = (Settings::default(), Show::default());
    let mut name = |t: f64, game: Game| show.frame(t, Some(&game), &fx, &keyboard(), None, None).name;
    let (jason, lucia) = (Game { character: JASON, ..Game::NOON }, Game { character: LUCIA, health: 60, cash: 900, ..Game::NOON });
    assert_eq!(name(1.0, jason), "normal");
    assert_eq!(name(2.0, Game { switching: true, ..jason }), "character");
    assert_eq!(name(4.0, Game { black: true, ..lucia }), "black");
    assert_eq!(name(6.0, Game { black: true, ..lucia }), "black");
    assert_eq!(name(8.0, lucia), "character");
    assert_eq!(name(11.0, lucia), "normal");
}

/// Damage and jumps show over the screen's colours, on the PC as well; flying is only seen where nothing else plays.
#[test]
fn what_happens_to_the_vehicle_shows() {
    let grid = vec![vec![[40, 200, 40]; 16]; 9];
    let drive = Game { vehicle: true, speed: 90, engine: 100, height: 0, ..Game::NOON };
    // the last picture of some seconds with the same values
    let after = |seconds: usize, game: Game, screen: Option<&Grid>| {
        let (fx, mut show) = (Settings { ambilight: screen.is_some(), ..Settings::default() }, Show::default());
        let f = (0..=seconds * 20).map(|i| show.frame(10.0 + i as f64 / 20.0, Some(&game), &fx, &keyboard(), None, screen)).last().unwrap();
        (f.looks.unwrap(), f.colors)
    };
    for screen in [None, Some(&grid)] {
        let quiet = after(2, drive, screen);
        assert_eq!(after(2, Game { engine: 60, ..drive }, screen), quiet);
        assert_eq!(after(2, Game { engine: 5, vehicle: false, ..drive }, screen).1, quiet.1);
        let (room, pc) = after(2, Game { engine: 5, ..drive }, screen);
        assert!(room.floor != quiet.0.floor && room.sky == quiet.0.sky && pc != quiet.1);
        let jump = after(2, Game { air: true, ..drive }, screen);
        assert!(jump.0 != quiet.0 && jump.1 != quiet.1);
        assert_eq!(after(8, Game { air: true, ..drive }, screen), after(8, drive, screen)); // a helicopter
        let flying = after(8, Game { air: true, height: 80, ..drive }, screen);
        assert_eq!(flying == after(8, drive, screen), screen.is_some());
        assert_eq!(after(8, Game { height: 80, ..drive }, screen), after(8, drive, screen)); // a boat over deep water
    }
}

#[test]
fn only_a_gain_of_ones_own_is_money() {
    use vice_lights_core::{effects::Alerts, game::Game, settings::Settings};
    let fx = Settings::default();
    let shows = |steps: &[(f64, Game)]| {
        let (mut alerts, mut t, mut seen) = (Alerts::default(), 0.0, false);
        for (seconds, game) in steps {
            let end = t + seconds;
            while t < end {
                seen |= alerts.update(game, t, &fx) == "money";
                t += 0.05;
            }
        }
        seen
    };
    let has = |character, cash| Game { character, cash, ..Game::NOON };
    const JASON: i64 = 0x072B_3FF4;
    const LUCIA: i64 = 0xD058_819F;
    // loaded: nothing at first, or not known, then what is in the wallet
    assert!(!shows(&[(3.0, has(JASON, 0)), (3.0, has(JASON, 3128))]));
    assert!(!shows(&[(3.0, has(JASON, -1)), (3.0, has(JASON, 3128))]));
    assert!(!shows(&[(20.0, Game { black: true, ..has(JASON, 0) }), (3.0, has(JASON, 3128))]));
    // Lucia's wallet comes late
    for late in [0.4, 2.0, 4.0] {
        assert!(!shows(&[(3.0, has(JASON, 500)), (late, has(LUCIA, 500)), (4.0, has(LUCIA, 9000))]));
        assert!(!shows(&[(3.0, has(JASON, 500)), (late, has(LUCIA, 0)), (4.0, has(LUCIA, 9000))]));
    }
    // gains: soon after the start, from nothing, after a switch, and when a mission ends in black
    assert!(shows(&[(1.0, has(JASON, 500)), (1.0, has(JASON, 510))]));
    assert!(shows(&[(6.0, has(JASON, 0)), (1.0, has(JASON, 10))]));
    assert!(shows(&[(3.0, has(JASON, 500)), (7.0, has(LUCIA, 9000)), (1.0, has(LUCIA, 9001))]));
    assert!(shows(&[(3.0, has(JASON, 500)), (2.0, Game { black: true, ..has(JASON, 500) }), (1.0, has(JASON, 900))]));
    assert!(!shows(&[(3.0, has(JASON, 500)), (3.0, has(JASON, 400))]));
}
