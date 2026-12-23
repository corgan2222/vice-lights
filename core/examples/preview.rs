//! Prints what a keyboard and a strip show for each effect, for tools that draw it: name, time, colours.
use vice_lights_core::effects::{Led, Leds};
use vice_lights_core::{game::Game, settings::Settings, show::Show, sound::Levels, tour};

fn main() {
    let keys = (0..132).map(|i| Led { x: f64::from(i % 22) / 21.0, y: f64::from(i / 22) / 5.0, device: 0 });
    let strip = (0..60).map(|i| Led { x: f64::from(i) / 59.0, y: 0.5, device: 1 });
    let leds = Leds::new(keys.chain(strip).collect());
    for effect in ["police", "low_health", "hit", "escaped", "dead", "cash", "character", "sky", "neon", "radio", "speed", "water", "focus", "fire", "rain", "lightning", "interior", "sound"] {
        let mut fx = Settings::default();
        tour::trial_settings(effect, &mut fx);
        fx.set(&format!("{effect}_at"), "pc");
        fx.set("sky_at", "pc");
        let (scenes, mut show) = (tour::trial(effect), Show::trial());
        for i in 0..160 {
            let t = f64::from(i) / 20.0;
            let s = tour::again(&scenes, t).unwrap();
            let levels = if s.music { Levels::synthetic(1000.0 + t) } else { Levels::default() };
            let game = Game { ..s.game };
            let f = show.frame(1000.0 + t, Some(&game), &fx, &leds, Some(&levels), None);
            if i % 4 == 0 {
                let hex: String = f.colors.iter().flatten().map(|v| format!("{v:02x}")).collect();
                println!("{effect} {t} {hex}");
            }
        }
    }
}
