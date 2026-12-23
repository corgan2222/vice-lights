//! What the game says. A value it does not give is -1, so one failing read never stops the rest.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Game {
    pub paused: bool,
    pub wanted: i64,
    pub health: i64,
    pub max_health: i64,
    pub hour: i64,
    pub minute: i64,
    /// Percent.
    pub rain: i64,
    pub vehicle: bool,
    /// km/h
    pub speed: i64,
    pub siren: bool,
    /// The station's hash, 0 or less without one.
    pub radio: i64,
    pub swim: bool,
    pub under: bool,
    pub fire: bool,
    pub focus: bool,
    pub interior: i64,
    pub cash: i64,
    /// As the game says it: about 2 on a usual day, 15 in a thunderstorm.
    pub wind: i64,
    /// Percent.
    pub snow: i64,
    /// Counts up while the player shoots.
    pub shots: i64,
    /// Something explodes nearby.
    pub blast: bool,
    /// The picture is black, or on its way there.
    pub black: bool,
    /// The game changes from one character to the other.
    pub switching: bool,
    /// Percent, of the vehicle the player is in.
    pub engine: i64,
    /// The vehicle has left the ground.
    pub air: bool,
    /// Metres between the vehicle and the ground, -1 on foot.
    pub height: i64,
    /// With a parachute, or on the way down before it opens.
    pub chute: bool,
    /// Who is played, by the hash of the name: `JASON`, `LUCIA` or somebody else.
    pub character: i64,
}

pub const JASON: i64 = 0x072B_3FF4;
pub const LUCIA: i64 = 0xD058_819F;

impl Game {
    /// No game yet.
    pub const NONE: Self = Self {
        paused: false, wanted: 0, health: -1, max_health: -1, hour: 12, minute: 0, rain: 0, vehicle: false, speed: -1,
        siren: false, radio: 0, swim: false, under: false, fire: false, focus: false, interior: 0, cash: -1,
        wind: -1, snow: 0, shots: 0, blast: false, black: false, switching: false, engine: -1, air: false, height: -1, chute: false, character: -1,
    };
    /// A quiet noon, in good health.
    pub const NOON: Self = Self { health: 100, max_health: 100, cash: 100, ..Self::NONE };

    pub fn radio_on(&self) -> bool {
        self.vehicle && self.radio > 0
    }
}
