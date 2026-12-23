//! What the tour plays without the game.
use crate::game::{Game, JASON, LUCIA};
use crate::settings::Settings;

pub struct Scene {
    pub seconds: f64,
    pub title: &'static str,
    pub game: Game,
    pub music: bool,
}

const fn scene(seconds: f64, title: &'static str, game: Game) -> Scene {
    Scene { seconds, title, game, music: false }
}

const NIGHT: Game = Game { hour: 23, ..Game::NOON };
const DRIVE: Game = Game { vehicle: true, radio: 305, ..NIGHT };
/// After the scene with the money.
const RICH: Game = Game { hour: 14, cash: 5100, ..Game::NOON };
const LATER: Game = Game { hour: 15, ..RICH };

pub const TOUR: [Scene; 22] = [
    scene(5.0, "Midday", Game::NOON),
    scene(5.0, "Sunset in Vice City", Game { hour: 19, minute: 45, ..Game::NOON }),
    scene(7.0, "Neon night", NIGHT),
    scene(4.0, "Driving, radio on", Game { speed: 40, ..DRIVE }),
    scene(4.0, "Faster", Game { speed: 120, ..DRIVE }),
    Scene { seconds: 8.0, title: "Sound mode: the lights dance to the radio", game: Game { speed: 80, ..DRIVE }, music: true },
    scene(4.0, "Top speed, another station", Game { speed: 200, radio: 130, ..DRIVE }),
    scene(5.0, "One star", Game { vehicle: true, speed: 150, wanted: 1, ..NIGHT }),
    scene(5.0, "Three stars: the ceiling joins in", Game { wanted: 3, ..NIGHT }),
    scene(5.0, "Five stars: the whole room", Game { wanted: 5, ..NIGHT }),
    scene(4.0, "Cops lost: green wave", NIGHT),
    scene(3.0, "Taking a hit", Game { health: 70, ..NIGHT }),
    scene(6.0, "Low health: heartbeat", Game { health: 20, ..NIGHT }),
    scene(3.0, "Better again", Game { hour: 10, ..Game::NOON }),
    scene(3.0, "Money", Game { hour: 10, ..RICH }),
    scene(7.0, "Swimming", Game { swim: true, ..RICH }),
    scene(6.0, "Under water", Game { swim: true, under: true, ..RICH }),
    scene(4.0, "Focus", Game { focus: true, ..RICH }),
    scene(6.0, "On fire", Game { fire: true, ..RICH }),
    scene(6.0, "Rain", Game { rain: 100, ..LATER }),
    scene(4.0, "Indoors", Game { interior: 1, ..LATER }),
    scene(6.0, "WASTED", Game { health: 0, ..LATER }),
];

/// The scene at this moment of the tour, None when it is over.
pub fn at(mut elapsed: f64) -> Option<&'static Scene> {
    TOUR.iter().find(|s| {
        let now = elapsed < s.seconds;
        elapsed -= s.seconds;
        now
    })
}

/// What shows one effect by itself, over and over. Empty for a name that is not an effect with scenes.
pub fn trial(effect: &str) -> Vec<Scene> {
    const DAY: Game = Game::NOON;
    let play = |scenes: &[(f64, Game)]| scenes.iter().map(|&(seconds, game)| scene(seconds, "", game)).collect::<Vec<_>>();
    let music = |game| vec![Scene { seconds: 600.0, title: "", game, music: true }];
    let hour = |hour| (1.6, Game { hour, ..DAY });
    match effect {
        "police" => play(&[1, 3, 5].map(|wanted| (4.0, Game { wanted, ..NIGHT }))),
        "low_health" => play(&[(60.0, Game { health: 20, ..NIGHT })]),
        "hit" => play(&[(1.5, NIGHT), (1.0, Game { health: 80, ..NIGHT })]),
        "shots" => play(&[(1.0, NIGHT), (1.0, Game { shots: 1, ..NIGHT }), (1.0, Game { shots: 2, ..NIGHT })]),
        "blasts" => play(&[(1.0, NIGHT), (3.0, Game { blast: true, ..NIGHT })]),
        "escaped" => play(&[(1.5, Game { wanted: 2, ..NIGHT }), (4.0, NIGHT)]),
        "dead" => play(&[(5.0, Game { health: 0, ..NIGHT }), (1.5, NIGHT)]),
        "cash" => play(&[(1.0, DAY), (2.5, RICH)]),
        "character" => {
            let (jason, lucia) = (Game { character: JASON, ..NIGHT }, Game { character: LUCIA, ..NIGHT });
            play(&[(3.0, Game { switching: true, ..jason }), (4.0, lucia), (3.0, Game { switching: true, ..lucia }), (4.0, jason)])
        }
        "sky" => play(&[5, 7, 9, 12, 16, 18, 19, 20, 21, 23].map(hour)),
        "neon" => play(&[(60.0, NIGHT)]),
        "radio" => play(&[305, 130, 77].map(|radio| (4.0, Game { vehicle: true, radio, ..DAY }))),
        "speed" => play(&[0, 50, 100, 150, 200, 100].map(|speed| (1.5, Game { vehicle: true, speed, ..NIGHT }))),
        "damage" => play(&[100, 35, 20, 4].map(|engine| (3.0, Game { vehicle: true, speed: 60, engine, ..NIGHT }))),
        "flying" => play(&[(6.0, Game { chute: true, ..DAY }), (4.0, Game { chute: true, ..NIGHT }), (2.0, DAY)]),
        "jump" => play(&[(1.0, Game { vehicle: true, speed: 120, ..NIGHT }), (2.5, Game { vehicle: true, speed: 120, air: true, ..NIGHT }), (1.0, Game { vehicle: true, speed: 90, ..NIGHT })]),
        "water" => play(&[(6.0, Game { swim: true, ..DAY }), (6.0, Game { swim: true, under: true, ..DAY })]),
        "focus" => play(&[(4.0, Game { focus: true, ..DAY }), (2.0, DAY)]),
        "fire" => play(&[(5.0, Game { fire: true, ..DAY }), (1.0, DAY)]),
        "rain" => play(&[(4.0, Game { rain: 100, ..DAY }), (4.0, Game { rain: 100, wind: 15, ..DAY }), (4.0, Game { snow: 100, ..DAY }), (3.0, DAY)]),
        "lightning" => play(&[(60.0, Game { rain: 100, ..NIGHT })]),
        "interior" => play(&[(4.0, Game { interior: 1, ..DAY }), (4.0, DAY)]),
        "sound" | "sound_radio" => music(DRIVE),
        "sound_indoors" => music(Game { interior: 1, ..NIGHT }),
        _ => vec![],
    }
}

/// The scene at this moment of scenes that repeat.
pub fn again(scenes: &[Scene], elapsed: f64) -> Option<&Scene> {
    let mut left = elapsed % scenes.iter().map(|s| s.seconds).sum::<f64>();
    scenes.iter().find(|s| {
        left -= s.seconds;
        left < 0.0
    })
}

/// The settings for trying out one effect: it is on, whatever its switch says, where the user wants it. "No
/// flashes" stays as the user has it.
pub fn trial_settings(effect: &str, fx: &mut Settings) {
    fx.enabled = true;
    fx.room = true;
    fx.set(effect, "true");
    fx.sound = effect.starts_with("sound");
    fx.ambilight = effect == "ambilight";
    if fx.sound {
        (fx.sound_radio, fx.sound_indoors) = (true, true);
    }
}
