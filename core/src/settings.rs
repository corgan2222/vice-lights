//! The switches and numbers of the effects.

pub trait Value: Sized {
    fn read(text: &str) -> Option<Self>;
}
impl Value for bool {
    fn read(text: &str) -> Option<Self> {
        match text.to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Some(true),
            "false" | "0" | "no" | "off" => Some(false),
            _ => None,
        }
    }
}
impl Value for f64 {
    fn read(text: &str) -> Option<Self> {
        text.parse().ok().filter(|v: &f64| v.is_finite())
    }
}

/// Where an effect plays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Places(u8);

impl Places {
    pub const NONE: Self = Self(0);
    pub const PC: Self = Self(1);
    /// The ceiling.
    pub const SKY: Self = Self(2);
    /// The two beside the screen.
    pub const LAMPS: Self = Self(4);
    pub const FLOOR: Self = Self(8);
    pub const ROOM: Self = Self(14);
    pub const ALL: Self = Self(15);
    const NAMES: [(&'static str, Self); 5] = [("pc", Self::PC), ("sky", Self::SKY), ("lamps", Self::LAMPS), ("floor", Self::FLOOR), ("ceiling", Self::SKY)];

    pub const fn and(self, more: Self) -> Self {
        Self(self.0 | more.0)
    }

    pub fn has(self, place: Self) -> bool {
        self.0 & place.0 != 0
    }

    pub fn names(self) -> impl Iterator<Item = &'static str> {
        Self::NAMES[..4].iter().filter(move |n| self.has(n.1)).map(|n| n.0)
    }
}

/// Names with anything between them: "pc, ceiling" as well as ["pc","sky"].
impl Value for Places {
    fn read(text: &str) -> Option<Self> {
        let names = text.split(|c: char| !c.is_ascii_alphabetic()).filter(|n| !n.is_empty() && !n.eq_ignore_ascii_case("none"));
        names.map(|n| Self::NAMES.iter().find(|x| x.0.eq_ignore_ascii_case(n)).map(|x| x.1)).try_fold(Self::NONE, |all, one| Some(all.and(one?)))
    }
}

macro_rules! settings {
    ($($(#[$doc:meta])* $name:ident: $kind:ty = $default:expr,)*) => {
        #[derive(Clone, Debug, PartialEq)]
        pub struct Settings { $($(#[$doc])* pub $name: $kind,)* }

        impl Default for Settings {
            fn default() -> Self { Self { $($name: $default,)* } }
        }

        impl Settings {
            /// Sets one by its name, within safe limits. False for a name or value that is not known.
            pub fn set(&mut self, name: &str, text: &str) -> bool {
                let known = match name {
                    $(stringify!($name) => Value::read(text.trim()).map(|v| self.$name = v).is_some(),)*
                    _ => false,
                };
                self.limit();
                known
            }
        }
    };
}

settings! {
    enabled: bool = true,
    /// No flashes: for people who are sensitive to flashing light.
    calm: bool = false,
    police: bool = true,
    /// Seconds between red and blue in the room; never under 0.4.
    police_seconds: f64 = 0.5,
    low_health: bool = true,
    low_health_percent: f64 = 30.0,
    hit: bool = true,
    /// The player shoots.
    shots: bool = true,
    /// Something explodes nearby.
    blasts: bool = true,
    escaped: bool = true,
    dead: bool = true,
    cash: bool = true,
    /// From Jason to Lucia and back.
    character: bool = true,
    /// Time of day on the ceiling.
    sky: bool = true,
    /// Pink and cyan at night.
    neon: bool = true,
    /// Every station has its own colours.
    radio: bool = true,
    /// The floor is the speedometer.
    speed: bool = true,
    /// km/h at which the speedometer is red.
    top_speed: f64 = 200.0,
    /// The vehicle's engine gives up.
    damage: bool = true,
    /// Parachute, helicopter, plane.
    flying: bool = true,
    /// A vehicle that is off the ground for a while.
    jump: bool = true,
    water: bool = true,
    focus: bool = true,
    fire: bool = true,
    rain: bool = true,
    lightning: bool = true,
    interior: bool = true,
    /// Music turns the lights into an equalizer ...
    sound: bool = true,
    /// ... while the radio plays in a vehicle,
    sound_radio: bool = true,
    /// ... indoors, where music with a steady bass plays (a club).
    sound_indoors: bool = true,
    /// The lights show what is on the screen ...
    ambilight: bool = false,
    police_at: Places = Places::ALL,
    low_health_at: Places = Places::ALL,
    hit_at: Places = Places::PC.and(Places::LAMPS),
    shots_at: Places = Places::PC.and(Places::LAMPS),
    blasts_at: Places = Places::ALL,
    escaped_at: Places = Places::ALL,
    dead_at: Places = Places::ALL,
    cash_at: Places = Places::LAMPS.and(Places::FLOOR),
    character_at: Places = Places::ALL,
    sky_at: Places = Places::ROOM,
    neon_at: Places = Places::LAMPS,
    radio_at: Places = Places::LAMPS,
    speed_at: Places = Places::FLOOR,
    damage_at: Places = Places::PC.and(Places::FLOOR),
    flying_at: Places = Places::ALL,
    jump_at: Places = Places::ALL,
    water_at: Places = Places::ROOM,
    focus_at: Places = Places::ROOM,
    fire_at: Places = Places::ROOM,
    rain_at: Places = Places::ROOM,
    lightning_at: Places = Places::SKY,
    interior_at: Places = Places::ROOM,
    sound_at: Places = Places::ALL,
    ambilight_at: Places = Places::ALL,
    /// Every light of the PC by itself: patterns that move, and colours as the eye sees them. Off: plain colours.
    gradient: bool = true,
    /// The lights of the room take part.
    room: bool = true,
    /// Percent, of everything on the PC's lights.
    pc_brightness: f64 = 100.0,
    /// Percent, while nothing happens: time of day, radio, speedometer, water ...
    normal_brightness: f64 = 100.0,
    /// Percent.
    ambilight_brightness: f64 = 100.0,
    /// Percent: how strong the flash of a shot is ...
    shots_strength: f64 = 70.0,
    /// ... and the ball of fire of an explosion.
    blasts_strength: f64 = 100.0,
}

impl Settings {
    fn limit(&mut self) {
        self.police_seconds = self.police_seconds.clamp(0.4, 2.0); // seizure risk below 0.4
        self.low_health_percent = self.low_health_percent.clamp(5.0, 90.0);
        self.top_speed = self.top_speed.clamp(60.0, 400.0);
        for percent in [&mut self.pc_brightness, &mut self.normal_brightness, &mut self.ambilight_brightness, &mut self.shots_strength, &mut self.blasts_strength] {
            *percent = percent.clamp(5.0, 100.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_stay_within_safe_limits() {
        let mut fx = Settings::default();
        assert!(fx.set("police_seconds", "0.05") && fx.set("calm", "yes") && fx.set("top_speed", "9999"));
        assert_eq!((fx.police_seconds, fx.calm, fx.top_speed), (0.4, true, 400.0));
        for (name, text) in [("unknown", "1"), ("calm", "maybe"), ("police_seconds", "NaN"), ("top_speed", "")] {
            let before = fx.clone();
            assert!(!fx.set(name, text), "{name}");
            assert_eq!(fx, before);
        }
    }

    #[test]
    fn places_go_by_their_names() {
        let mut fx = Settings::default();
        for (text, want) in [("pc, Ceiling", Places::PC.and(Places::SKY)), (r#"["lamps","floor"]"#, Places::LAMPS.and(Places::FLOOR)), ("", Places::NONE), ("none", Places::NONE)] {
            assert!(fx.set("neon_at", text));
            assert_eq!(fx.neon_at, want);
        }
        assert!(!fx.set("neon_at", "pc, moon"));
        assert_eq!(Places::ALL.names().collect::<Vec<_>>(), ["pc", "sky", "lamps", "floor"]);
    }
}
