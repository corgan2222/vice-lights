//! One frame: what the game says, what is heard and seen, and out of it everything the lights show.
use crate::effects::{self, Alerts, CLEAR, Director, Grid, Leds, Looks, Rgba};
use crate::game::Game;
use crate::paint;
use crate::settings::{Places, Settings};
use crate::sound::Levels;

#[derive(Default)]
pub struct Show {
    alerts: Alerts,
    director: Director,
}

impl Show {
    /// For trying out one effect: lightning strikes every few seconds.
    pub fn trial() -> Self {
        let mut show = Self::default();
        show.director.bolts = (1.5, 3.0);
        show
    }
}

pub struct Frame {
    /// What is going on, for the status line.
    pub name: String,
    /// None: the room is not ours and gets its own light back.
    pub looks: Option<Looks>,
    pub colors: Vec<Rgba>,
    /// Whether sound can matter at all right now. Nobody listens otherwise.
    pub listen: bool,
    /// Whether the picture on the screen can matter.
    pub watch: bool,
}

impl Show {
    /// `game` is None while there is none, or it loads. `now` counts seconds and never goes back.
    pub fn frame(&mut self, now: f64, game: Option<&Game>, fx: &Settings, leds: &Leds, levels: Option<&Levels>, screen: Option<&Grid>) -> Frame {
        let dark = |name: &str| Frame { name: name.into(), looks: None, colors: vec![CLEAR; leds.len()], listen: false, watch: false };
        let Some(game) = game else {
            return dark(if fx.enabled { "waiting" } else { "off" });
        };
        let name = self.alerts.update(game, now, fx);
        if !fx.enabled || game.paused {
            return dark("off");
        }
        let listen = effects::sound_wanted(game, fx);
        let dancing = levels.filter(|l| effects::sound_on(game, fx, l, now));
        let watch = fx.ambilight && fx.ambilight_at != Places::NONE && dancing.is_none();
        let screen = screen.filter(|_| watch);
        let pc = |at: Places| at.has(Places::PC);
        let base = match (dancing, screen) {
            (Some(levels), _) if pc(fx.sound_at) => Some(effects::pc_sound(levels, leds, game, now)),
            (_, Some(screen)) if pc(fx.ambilight_at) => effects::pc_screen(screen, leds).map(|mut colors| {
                effects::dim(&mut colors, fx.ambilight_brightness);
                colors
            }),
            _ => None,
        };
        let (looks, base) = self.director.look(&self.alerts, game, now, fx, leds, dancing, screen, base);
        let mut colors = self.alerts.pc(now, leds, fx, base);
        effects::dim(&mut colors, fx.pc_brightness);
        if fx.gradient {
            paint::for_leds(&mut colors);
        }
        if game.black {
            // The picture is black: so is everything else
            return Frame { name: "black".into(), looks: Some(looks.black()), colors: vec![[0, 0, 0, 255]; leds.len()], listen, watch };
        }
        let name = if dancing.is_some() && name == "normal" { "music".into() } else { name };
        Frame { name, looks: Some(looks), colors, listen, watch }
    }
}
