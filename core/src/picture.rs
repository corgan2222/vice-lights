//! Pictures that stand in for the screen, to try out the ambilight without the game. They all move slowly:
//! nothing here may flash.
use std::f64::consts::TAU;

use crate::effects::{BLACK, Grid, Rgb, hue, mix};

pub const WIDTH: usize = 16;
pub const HEIGHT: usize = 9;
pub const NAMES: [&str; 8] = ["orbit", "sides", "rainbow", "sunset", "neon", "drive", "ocean", "fire"];
/// How long the show stays with one picture, and how long it fades into the next.
const STAY: f64 = 8.0;
const FADE: f64 = 1.5;

/// From 0 to 1 and back, softly.
fn wave(v: f64) -> f64 {
    0.5 - 0.5 * (v * TAU).cos()
}

/// Where a cell lies around the middle of the screen, as a part of a full turn; 0 is the top.
fn turn(x: f64, y: f64) -> f64 {
    ((x - 0.5) * 16.0 / 9.0).atan2(0.5 - y).rem_euclid(TAU) / TAU
}

fn through(stops: &[Rgb], k: f64) -> Rgb {
    let at = k.clamp(0.0, 1.0) * (stops.len() - 1) as f64;
    let i = (at as usize).min(stops.len() - 2);
    mix(stops[i], stops[i + 1], at - i as f64)
}

/// One cell: x and y from 0 to 1, y downwards.
fn cell(name: &str, x: f64, y: f64, t: f64) -> Rgb {
    match name {
        // one light goes around the screen and changes its colour on the way
        "orbit" => {
            let away = (turn(x, y) - t / 8.0).rem_euclid(1.0);
            let near = (1.0 - away.min(1.0 - away) / 0.16).max(0.0);
            mix(BLACK, hue(t / 24.0), near * near)
        }
        // every side its own colour, to see whether each lamp sits where the settings say
        "sides" => {
            let (dx, dy) = ((x - 0.5).abs(), (y - 0.5).abs());
            let color: Rgb = if dx > dy { if x < 0.5 { [255, 0, 0] } else { [0, 60, 255] } } else if y < 0.5 { [0, 255, 0] } else { [255, 220, 0] };
            mix(BLACK, color, 0.75 + 0.25 * wave(t / 6.0))
        }
        "rainbow" => hue(turn(x, y) + t / 10.0),
        // Vice City in the evening: the sun wanders over the water
        "sunset" => {
            let sky = through(&[[70, 20, 130], [255, 50, 150], [255, 150, 40]], y / 0.62);
            let water = mix([0, 70, 110], [255, 120, 80], 0.35 * wave(x * 2.0 + t / 5.0));
            let sun = 0.15 + 0.7 * wave(t / 40.0);
            let glow = (1.0 - ((x - sun).powi(2) * 3.0 + (y - 0.5).powi(2) * 6.0).sqrt() / 0.45).max(0.0);
            mix(if y < 0.62 { sky } else { water }, [255, 240, 150], glow)
        }
        "neon" => mix([255, 0, 160], [0, 230, 255], wave(x + y * 0.4 - t / 6.0)),
        // at night on the road: street lamps come out of the middle and pass on both sides
        "drive" => {
            let p = (t / 3.0).fract();
            let lamp = (1.0 - ((x - 0.5).abs() - 0.5 * p).abs() / 0.14).max(0.0) * wave(p).powf(0.6) * (1.0 - y * 0.6);
            let road = mix([4, 8, 40], [30, 10, 70], y);
            let dash = if y > 0.6 && (x - 0.5).abs() < 0.07 { 0.5 * wave(y * 2.0 - t / 1.5) } else { 0.0 };
            mix(mix(road, [255, 255, 255], dash), [255, 170, 60], lamp)
        }
        "ocean" => {
            let swell = wave(x * 1.5 - t / 5.0 + 0.15 * (y * 5.0 + t / 2.0).sin());
            mix(BLACK, mix([0, 40, 170], [0, 230, 200], swell), 1.0 - 0.55 * y)
        }
        "fire" => {
            let flicker = 0.55 + 0.25 * (x * 9.0 + t * 1.3).sin() * (x * 4.0 - t * 0.9).sin() + 0.2 * wave(x * 2.0 + t / 3.0);
            through(&[BLACK, [150, 0, 0], [255, 90, 0], [255, 220, 60]], y.powf(1.3) * flicker * 1.5)
        }
        _ => BLACK,
    }
}

fn draw(name: &str, t: f64) -> Grid {
    let middle = |i: usize, n: usize| (i as f64 + 0.5) / n as f64;
    (0..HEIGHT).map(|r| (0..WIDTH).map(|c| cell(name, middle(c, WIDTH), middle(r, HEIGHT), t)).collect()).collect()
}

/// The picture of this name `t` seconds after it began, with the name of what it shows: "show" plays them
/// all, one after the other. None for a name that is none.
pub fn picture(name: &str, t: f64) -> Option<(&'static str, Grid)> {
    if name != "show" {
        let name = NAMES.into_iter().find(|n| *n == name)?;
        return Some((name, draw(name, t)));
    }
    let (at, since) = ((t / STAY) as usize, t % STAY);
    let name = NAMES[at % NAMES.len()];
    let mut grid = draw(name, t);
    if at > 0 && since < FADE {
        let before = draw(NAMES[(at - 1) % NAMES.len()], t);
        for (row, old) in grid.iter_mut().zip(before) {
            for (new, old) in row.iter_mut().zip(old) {
                *new = mix(old, *new, since / FADE);
            }
        }
    }
    Some((name, grid))
}
