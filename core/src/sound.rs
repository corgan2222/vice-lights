//! Music as levels for the lights. Each short piece of sound becomes a few numbers and is dropped.
use std::f64::consts::PI;

pub const BANDS: usize = 8;
/// Hz; the bands are the gaps between them.
const EDGES: [f64; BANDS + 1] = [40.0, 90.0, 180.0, 350.0, 700.0, 1400.0, 2800.0, 5600.0, 12000.0];
/// Samples per look: 21 ms at 48 kHz, enough for a 47 Hz bass line.
pub const WINDOW: usize = 1024;
/// Below this, a level is noise, not music.
const SILENT: f64 = 0.0008;

/// The spectrum of 2^n real samples as (real, imaginary), plain radix-2.
fn fft(values: &[f64]) -> Vec<(f64, f64)> {
    let n = values.len();
    debug_assert!(n.is_power_of_two() && n > 1);
    let bits = n.trailing_zeros();
    let mut out: Vec<(f64, f64)> = (0..n).map(|i| (values[i.reverse_bits() >> (usize::BITS - bits)], 0.0)).collect();
    let mut size = 2;
    while size <= n {
        let half = size / 2;
        for k in 0..half {
            let (sin, cos) = (-2.0 * PI * k as f64 / size as f64).sin_cos();
            for a in (k..n).step_by(size) {
                let (re, im) = out[a + half];
                let (x, b) = (out[a], (re * cos - im * sin, re * sin + im * cos));
                out[a] = (x.0 + b.0, x.1 + b.1);
                out[a + half] = (x.0 - b.0, x.1 - b.1);
            }
        }
        size *= 2;
    }
    out
}

/// Loudness of each band of one window of samples (-1 to 1), not yet scaled to 0 to 1.
fn bands(mono: &[f64], rate: f64) -> [f64; BANDS] {
    let window = |i: usize| 0.5 - 0.5 * (2.0 * PI * i as f64 / (WINDOW - 1) as f64).cos();
    let spectrum = fft(&mono.iter().enumerate().map(|(i, s)| s * window(i)).collect::<Vec<_>>());
    let bin = |hz: f64| (hz * WINDOW as f64 / rate).round_ties_even() as usize;
    std::array::from_fn(|i| {
        let first = bin(EDGES[i]).max(1);
        if first >= WINDOW / 2 {
            return 0.0; // a slow source has no treble
        }
        let last = bin(EDGES[i + 1]).min(WINDOW / 2).max(first + 1);
        let power: f64 = spectrum[first..last].iter().map(|(re, im)| re * re + im * im).sum();
        (power / (last - first) as f64).sqrt() / (WINDOW as f64 / 4.0)
    })
}

/// Smoothed levels from 0 to 1. The loudest moments of the last half minute count as 1, so quiet and loud
/// music both move the lights; a rising band is followed at once, a falling one sinks slowly.
#[derive(Clone, Debug)]
pub struct Levels {
    pub bands: [f64; BANDS],
    pub left: f64,
    pub right: f64,
    /// How steady the bass is: high in a club, low for talk and street noise.
    pub thump: f64,
    peak: f64,
    /// The last moment with music.
    heard_at: f64,
    /// Since when there has been music without a break.
    since: Option<f64>,
}

impl Default for Levels {
    fn default() -> Self {
        Self { bands: [0.0; BANDS], left: 0.0, right: 0.0, thump: 0.0, peak: SILENT * 4.0, heard_at: f64::NEG_INFINITY, since: None }
    }
}

impl Levels {
    /// One window of sound: `WINDOW` samples for each side.
    pub fn feed(&mut self, left: &[f64], right: &[f64], rate: f64, now: f64, calm: bool) {
        assert!(left.len() == WINDOW && right.len() == WINDOW);
        let raw = bands(&left.iter().zip(right).map(|(a, b)| (a + b) / 2.0).collect::<Vec<_>>(), rate);
        let loudest = raw.iter().copied().fold(0.0, f64::max);
        self.peak = (self.peak * 0.998).max(loudest).max(SILENT * 4.0);
        let fall = if calm { 0.93 } else { 0.75 };
        for (band, value) in self.bands.iter_mut().zip(raw) {
            let level = if value > SILENT { (value / self.peak).min(1.0) } else { 0.0 };
            *band = if level > *band && !calm { level } else { *band * fall + level * (1.0 - fall) };
        }
        self.thump = self.thump * 0.97 + self.bands[0] * 0.03;
        for (side, samples) in [(&mut self.left, left), (&mut self.right, right)] {
            let level = (samples.iter().map(|s| s * s).sum::<f64>() / samples.len() as f64).sqrt() / (self.peak * 3.0);
            *side = level.min(1.0).max(*side * fall);
        }
        if loudest > SILENT {
            self.heard_at = now;
            self.since.get_or_insert(now);
        } else if now - self.heard_at > 1.5 {
            self.since = None;
        }
    }

    /// No sound arrived: everything sinks.
    pub fn quiet(&mut self, now: f64) {
        self.bands.iter_mut().for_each(|b| *b *= 0.8);
        self.left *= 0.8;
        self.right *= 0.8;
        self.thump *= 0.97;
        if now - self.heard_at > 1.5 {
            self.since = None;
        }
    }

    /// Seconds of music without a break, 0 when there is none.
    pub fn music_for(&self, now: f64) -> f64 {
        self.since.filter(|_| now - self.heard_at < 1.5).map_or(0.0, |since| now - since)
    }

    /// Levels of a made-up tune, for the tour: a bass drum, a wandering melody, hi-hats.
    pub fn synthetic(t: f64) -> Self {
        let beat = (t * 2.0) % 1.0;
        let melody = |i: f64| 0.25 + 0.75 * (t * (1.3 + i * 0.37) + i).sin().max(0.0).powi(2);
        Self {
            bands: [
                (1.0 - beat * 3.0).max(0.0), (0.9 - beat * 2.0).max(0.0), melody(0.0), melody(1.0), melody(2.0), melody(3.0),
                if (t * 4.0) % 1.0 < 0.25 { 0.8 } else { 0.2 }, if (t * 8.0) % 1.0 < 0.3 { 0.6 } else { 0.1 },
            ],
            left: 0.4 + 0.5 * (t * 1.7).sin().max(0.0),
            right: 0.4 + 0.5 * (t * 1.7 + 2.0).sin().max(0.0),
            thump: 0.6,
            since: Some(t - 60.0),
            heard_at: t,
            ..Self::default()
        }
    }
}
