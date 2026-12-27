//! Reads the game's values. Only on the tick thread, and only reading.
use vice_lights_core::game::Game;

use crate::vicehook::Event;
use crate::vise::Host;

/// The money in the player's inventory. Its count is what is in the purse. The quantity in a pathset
/// (0x96F2DE61), which VISE's helpers ask for, is always 20000, whatever the purse holds.
const CASH: u64 = 0x7C40_7083;

macro_rules! natives {
    ($($field:ident: $name:literal,)*) => {
        /// The game functions used, by their hash. One this loader does not know is None and its value stays -1.
        pub struct Natives { $($field: Option<u64>,)* }
        impl Natives {
            /// With the names of those that are missing.
            pub fn find(host: &Host) -> (Self, Vec<&'static str>) {
                let found = Self { $($field: host.native($name).or_else(|| host.native(other_name($name)?)),)* };
                let missing = [$(($name, found.$field.is_none()),)*];
                (found, missing.into_iter().filter(|m| m.1).map(|m| m.0).collect())
            }

            /// The name of a function by its hash, for the log.
            fn name(&self, hash: u64) -> &'static str {
                $(if self.$field == Some(hash) { return $name; })*
                "none"
            }
        }
    };
}

natives! {
    player: "PLAYER::PLAYER_PED_ID",
    wanted: "PLAYER::GET_PLAYER_WANTED_LEVEL",
    health: "ENTITY::GET_ENTITY_HEALTH",
    max_health: "ENTITY::GET_ENTITY_MAX_HEALTH",
    hour: "CLOCK::GET_CLOCK_HOURS",
    minute: "CLOCK::GET_CLOCK_MINUTES",
    rain: "MISC::GET_RAIN_LEVEL",
    in_vehicle: "PED::IS_PED_IN_ANY_VEHICLE",
    vehicle: "PED::GET_VEHICLE_PED_IS_USING",
    speed: "ENTITY::GET_ENTITY_SPEED",
    siren: "VEHICLE::IS_VEHICLE_SIREN_ON",
    radio: "AUDIO::_GET_PLAYER_RADIO_STATION_HASH",
    swim: "PED::IS_PED_SWIMMING",
    under: "PED::IS_PED_SWIMMING_UNDER_WATER",
    fire: "FIRE::IS_ENTITY_ON_FIRE",
    focus: "PLAYER::IS_SPECIAL_ABILITY_ACTIVE",
    interior: "INTERIOR::GET_INTERIOR_FROM_ENTITY",
    inventory: "INVENTORY::_INVENTORY_GET_INVENTORY_ID_FROM_PED",
    wind: "MISC::GET_WIND_SPEED",
    snow: "MISC::GET_SNOW_LEVEL",
    shooting: "PED::IS_PED_SHOOTING",
    coords: "ENTITY::GET_ENTITY_COORDS",
    explosion: "FIRE::IS_EXPLOSION_IN_SPHERE",
    engine: "VEHICLE::GET_VEHICLE_ENGINE_HEALTH",
    air: "ENTITY::IS_ENTITY_IN_AIR",
    height: "ENTITY::GET_ENTITY_HEIGHT_ABOVE_GROUND",
    chute: "PED::GET_PED_PARACHUTE_STATE",
    free_fall: "PED::IS_PED_IN_PARACHUTE_FREE_FALL",
    black: "CAM::IS_SCREEN_FADED_OUT",
    fading: "CAM::IS_SCREEN_FADING_OUT",
    switching: "STREAMING::IS_PLAYER_SWITCH_IN_PROGRESS",
    character: "PLAYER::VI_GET_PLAYER_CHARACTER_HASH",
    amount: "INVENTORY::_INVENTORY_GET_ITEM_QUANTITY_WITH_ITEMID",
}

/// ViceHook and VISE do not call all of the game's functions the same.
fn other_name(name: &str) -> Option<&'static str> {
    Some(match name {
        "CAM::IS_SCREEN_FADED_OUT" => "CAMERA::IS_SCREEN_FADED_OUT",
        "CAM::IS_SCREEN_FADING_OUT" => "CAMERA::IS_SCREEN_FADING_OUT",
        "PLAYER::VI_GET_PLAYER_CHARACTER_HASH" => "PLAYER::_GET_PLAYER_CHARACTER_HASH",
        "INVENTORY::_INVENTORY_GET_ITEM_QUANTITY_WITH_ITEMID" => "INVENTORY::_INVENTORY_GET_INVENTORY_ITEM_COUNT_WITH_ITEMID",
        _ => return None,
    })
}

/// An explosion within this many metres shows.
const NEAR: f32 = 60.0;

/// What is read together in one tick. Every call into the game costs a good part of a millisecond on some
/// runners, and all of them at once made the game stutter.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part {
    /// Who the player is. Seldom: the handle stays the same for a long time.
    Player,
    Health,
    Wanted,
    Vehicle,
    Water,
    Body,
    Purse,
    Sky,
}

/// The health most often, for a hit shows at once; then the stars and the vehicle; the rest once a round.
const ORDER: [Part; 16] = {
    use Part::*;
    [Health, Vehicle, Wanted, Water, Health, Vehicle, Player, Body, Health, Vehicle, Wanted, Purse, Health, Vehicle, Wanted, Sky]
};

pub struct Reader {
    natives: Natives,
    game: Game,
    ped: Option<[u64; 2]>,
    /// The vehicle the player is in.
    car: Option<[u64; 2]>,
    next: usize,
    /// Counts the times the player's turn came.
    rounds: u32,
    /// Somebody else is played now: the figure is another one.
    renew: bool,
    /// ViceHook tells of the stars, vehicles and the player's figure: the game is not asked for them, except
    /// in one round of many, to see that nothing was missed.
    told: bool,
    /// Everything is read, as at the start.
    all: bool,
    /// How often the game said something else than the events.
    missed: u32,
    /// What was read last, and how long it took.
    pub last: (Part, std::time::Duration),
    /// The call of it that took longest.
    pub slowest: (&'static str, std::time::Duration),
}

impl Reader {
    pub fn new(natives: Natives) -> Self {
        Self { natives, game: Game::NONE, ped: None, car: None, next: 0, rounds: 0, renew: false, told: false, all: false, missed: 0, last: (Part::Player, std::time::Duration::ZERO), slowest: ("none", std::time::Duration::ZERO) }
    }

    /// Reads the next part. The game as far as it is known; None while there is no player, as in a loading
    /// screen. With a new player everything is read once.
    pub fn step(&mut self, host: &Host) -> Option<Game> {
        let began = std::time::Instant::now();
        let part = ORDER[self.next % ORDER.len()];
        self.next += 1;
        self.slowest = ("none", std::time::Duration::ZERO);
        if self.ped.is_none() {
            self.all = true;
            [Part::Player, Part::Health, Part::Wanted, Part::Vehicle, Part::Water, Part::Body, Part::Purse, Part::Sky].into_iter().for_each(|p| self.read(p, host));
            self.all = false;
        } else {
            self.read(part, host);
        }
        if self.renew {
            [Part::Player, Part::Body, Part::Health].into_iter().for_each(|p| self.read(p, host));
        }
        self.last = (part, began.elapsed());
        self.ped.map(|_| self.game)
    }

    /// Whether ViceHook tells what happens. What it told before anybody listened is lost, a new figure as well:
    /// the one of the loading screen would be read for ever, and it is dead some time.
    pub fn listen(&mut self, told: bool) {
        self.renew |= told && !self.told;
        self.told = told;
    }

    /// What ViceHook told.
    pub fn hear(&mut self, event: Event) {
        match event {
            Event::Wanted(stars) => self.game.wanted = stars.clamp(0, 6),
            Event::Vehicle(inside) => self.game.vehicle = inside,
            Event::Died => self.game.health = 0,
            Event::Spawned => self.renew = true,
        }
    }

    /// Whether to ask the game for what ViceHook tells.
    fn asks(&self) -> bool {
        !self.told || self.all || self.rounds % 40 == 0
    }

    /// In every frame: the game says only in the very frame of a shot that the player shoots.
    pub fn watch(&mut self, host: &Host) {
        if let (Some(ped), Some(shooting)) = (self.ped, self.natives.shooting)
            && host.call(shooting, &ped).is_ok_and(|r| r[0] as u32 != 0)
        {
            self.game.shots += 1;
        }
    }

    fn read(&mut self, part: Part, host: &Host) {
        // Each value sits in the low 32 bits of its cell, except where it is a 64-bit one.
        let slowest = std::cell::Cell::new(self.slowest);
        let call = |f: Option<u64>, args: &[u64]| {
            let began = std::time::Instant::now();
            let answer = f.and_then(|f| host.call(f, args).ok());
            if began.elapsed() > slowest.get().1 {
                slowest.set((self.natives.name(f.unwrap_or(0)), began.elapsed()));
            }
            answer
        };
        let int = |f, args: &[u64]| call(f, args).map_or(-1, |r| i64::from(r[0] as i32));
        let yes = |f, args: &[u64]| call(f, args).is_some_and(|r| r[0] as u32 != 0);
        let float = |f, args: &[u64], scale: f32| {
            call(f, args).map(|r| f32::from_bits(r[0] as u32)).filter(|v| v.is_finite()).map_or(-1, |v| (v * scale + 0.5).floor() as i64)
        };
        // An entity handle takes two cells, and so does an argument that is one.
        let entity = |f, args: &[u64]| call(f, args).map(|r| [r[0], r[1]]).filter(|h| *h != [0, 0]);
        let (asks, compares) = (self.asks(), self.told && !self.all);
        let (n, g, seat) = (&self.natives, &mut self.game, &mut self.car);
        // Asking who the player is took 17 to 27 ms on a runner, every other call a hundredth of a millisecond,
        // and the answer stays the same for a long time: twice a minute is enough, and at once when the health
        // cannot be read any more. Where ViceHook tells of a new figure, seldom;
        // but somebody dead may be the figure of before.
        if part == Part::Player {
            self.rounds += 1;
            if std::mem::take(&mut self.renew) || self.ped.is_none() || self.rounds % if self.told { 160 } else { 40 } == 0 || (g.health == 0 && self.rounds % 4 == 0) || g.health < 0 {
                self.ped = entity(n.player, &[]);
            }
        }
        let Some(ped) = self.ped else {
            self.slowest = slowest.get();
            return;
        };
        let [a, b] = ped;
        match part {
            Part::Player => {}
            Part::Health => {
                g.health = int(n.health, &ped);
                // Here because the game knows of an explosion for about 0.3 seconds only (measured in the game).
                // A place takes two cells, as the game gives it; -1 for any kind of explosion
                g.blast = call(n.coords, &[a, b, 0]).is_some_and(|at| yes(n.explosion, &[u64::from(u32::MAX), at[0], at[1], u64::from(NEAR.to_bits())]));
                let was = std::mem::replace(&mut g.black, yes(n.black, &[]) || yes(n.fading, &[]));
                self.renew |= was && !g.black; // after a loading screen
                let before = std::mem::replace(&mut g.switching, yes(n.switching, &[]));
                self.renew |= before && !g.switching;
            }
            Part::Wanted => {
                if asks {
                    let stars = int(n.wanted, &ped).clamp(0, 6);
                    self.missed += u32::from(compares && stars != g.wanted);
                    g.wanted = stars;
                }
            }
            Part::Vehicle => {
                if asks {
                    let inside = yes(n.in_vehicle, &[a, b, 0, 0, 0]);
                    self.missed += u32::from(compares && inside != g.vehicle);
                    g.vehicle = inside;
                }
                (g.speed, g.siren, g.radio, g.air) = (-1, false, 0, false);
                let before = *seat;
                *seat = g.vehicle.then(|| entity(n.vehicle, &[a, b, 0])).flatten();
                if *seat != before {
                    (g.engine, g.height) = (-1, -1); // another one's
                }
                if g.vehicle {
                    if let Some(car) = *seat {
                        g.speed = float(n.speed, &car, 3.6); // m/s to km/h
                        g.siren = yes(n.siren, &car);
                        g.air = yes(n.air, &car);
                    }
                    g.radio = call(n.radio, &[]).map_or(-1, |r| i64::from(r[0] as u32));
                }
            }
            Part::Water => {
                (g.swim, g.under, g.fire) = (yes(n.swim, &ped), yes(n.under, &ped), yes(n.fire, &ped));
                let who = call(n.character, &[0]).map_or(-1, |r| i64::from(r[0] as u32));
                self.renew |= who > 0 && g.character != who;
                g.character = who;
                // 1 it opens, 2 it is open
                g.chute = matches!(int(n.chute, &ped), 1 | 2) || yes(n.free_fall, &ped);
            }
            Part::Body => {
                (g.focus, g.interior, g.max_health) = (yes(n.focus, &[a, b, 0]), int(n.interior, &ped), int(n.max_health, &[a, b, 0]));
                if let Some([c, d]) = *seat {
                    // 1000 when new, below 0 when it burns
                    let engine = call(n.engine, &[c, d]).map(|r| f32::from_bits(r[0] as u32)).filter(|v| v.is_finite());
                    g.engine = engine.map_or(-1, |v| (v / 10.0).clamp(0.0, 100.0).round() as i64);
                    g.height = float(n.height, &[c, d, 0], 1.0);
                }
            }
            Part::Purse => {
                g.cash = match int(n.inventory, &ped) {
                    -1 | 0 => -1,
                    id => int(n.amount, &[id as i32 as u32 as u64, CASH, 1]),
                }
            }
            Part::Sky => {
                (g.hour, g.minute, g.rain) = (int(n.hour, &[]), int(n.minute, &[]), float(n.rain, &[], 100.0));
                (g.snow, g.wind) = (float(n.snow, &[], 100.0), float(n.wind, &[], 1.0));
            }
        }
        self.slowest = slowest.get();
        // Once can be an event that is still on its way. More often: they do not come, as after a reload of ViceHook
        if self.missed > 2 {
            (self.told, self.missed) = (false, 0);
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::vise::{Handle, NativeCall, OK, Str, Tick};
    use std::ffi::c_void;
    use std::cell::Cell;

    // Each test has its own game: tests run side by side
    thread_local! {
        static CALLS: Cell<usize> = const { Cell::new(0) };
        static HEALTH: Cell<i32> = const { Cell::new(150) };
        static HOUR: Cell<i32> = const { Cell::new(9) };
        static WHO: Cell<i32> = const { Cell::new(1) };
        static PED: Cell<i32> = const { Cell::new(7) };
        static SHOOTS: Cell<i32> = const { Cell::new(0) };
    }

    /// A function's number, made of its name.
    fn number(name: &[u8]) -> u64 {
        name.iter().fold(7u64, |n, byte| n.wrapping_mul(31).wrapping_add(u64::from(*byte)))
    }

    extern "C" fn log(_: *mut c_void, _: i32, _: Str) {}
    extern "C" fn tick(_: *mut c_void, _: Tick, _: *mut c_void, _: *mut Handle) -> i32 {
        OK
    }
    extern "C" fn untick(_: *mut c_void, _: Handle) -> i32 {
        OK
    }
    extern "C" fn capability(_: *mut c_void, _: Str, there: *mut i32) -> i32 {
        unsafe { *there = 1 };
        OK
    }
    extern "C" fn resolve(_: *mut c_void, name: Str, hash: *mut u64) -> i32 {
        unsafe { *hash = number(std::slice::from_raw_parts(name.data, name.len)) };
        OK
    }
    extern "C" fn invoke(_: *mut c_void, hash: u64, call: *mut NativeCall) -> i32 {
        CALLS.set(CALLS.get() + 1);
        let is = |name: &str| hash == number(name.as_bytes());
        let value = match () {
            // the player's figure, by both ways to it
            () if is("PLAYER::PLAYER_PED_ID") || is("PLAYER::GET_PLAYER_PED") => PED.get(),
            () if is("PLAYER::VI_GET_PLAYER_CHARACTER_HASH") => WHO.get(),
            () if is("PED::IS_PED_SHOOTING") => SHOOTS.get(),
            () if is("ENTITY::GET_ENTITY_HEALTH") => HEALTH.get(),
            () if is("CLOCK::GET_CLOCK_HOURS") => HOUR.get(),
            _ => 0,
        };
        unsafe { (*call).returns = [value as u32 as u64, 1, 0, 0] };
        OK
    }

    /// A game that answers every call at once.
    pub fn host() -> Host {
        Host {
            size: size_of::<Host>() as u32, abi_major: 1, abi_minor: 1, ctx: std::ptr::null_mut(), log, register_tick: tick, unregister_tick: untick,
            query_capability: capability, register_ui: std::ptr::null(), unregister_ui: std::ptr::null(), invoke_native: invoke,
            invoke_interface: std::ptr::null(), resolve_native_name: resolve,
        }
    }

    /// The loading screen has a figure of its own. It was read for ever: no shots, no explosions, and red light once
    /// it was gone.
    #[test]
    fn the_figure_of_the_loading_screen_is_forgotten() {
        let host = host();
        let mut reader = Reader::new(Natives::find(&host).0);
        reader.step(&host);
        PED.set(8); // nobody listens yet
        reader.listen(true);
        reader.step(&host);
        assert_eq!(reader.ped, Some([8, 1]));
        // Dead, and another figure lives, without a word from ViceHook
        HEALTH.set(0);
        PED.set(9);
        (0..ORDER.len() * 6).for_each(|_| _ = reader.step(&host));
        assert_eq!(reader.ped, Some([9, 1]));
    }

    #[test]
    fn what_vicehook_tells_is_not_asked_for() {
        let host = host();
        let count = |told: bool| {
            let mut reader = Reader::new(Natives::find(&host).0);
            reader.step(&host);
            reader.listen(told);
            reader.step(&host);
            reader.next = 0;
            CALLS.set(0);
            (0..ORDER.len()).for_each(|_| assert!(reader.step(&host).is_some()));
            (reader, CALLS.get())
        };
        let ((_, asked), (mut reader, told)) = (count(false), count(true));
        assert!(told + 7 <= asked, "{told} calls instead of {asked}"); // the vehicle four times, the stars three times
        reader.hear(Event::Wanted(3));
        reader.hear(Event::Vehicle(true));
        let game = reader.step(&host).unwrap();
        assert_eq!((game.wanted, game.vehicle), (3, true));
        reader.hear(Event::Died);
        assert_eq!(reader.game.health, 0);
        PED.set(9);
        reader.hear(Event::Spawned);
        reader.step(&host);
        assert_eq!(reader.ped, Some([9, 1]));
        // Nothing comes any more and the game says otherwise, again and again: it is asked as before
        for _ in 0..41 * 6 {
            for _ in 0..ORDER.len() {
                reader.step(&host);
            }
            reader.hear(Event::Wanted(3));
        }
        assert!(!reader.told);
    }

    #[test]
    fn another_character_is_another_figure() {
        let host = host();
        let mut reader = Reader::new(Natives::find(&host).0);
        reader.step(&host);
        (WHO.set(2), PED.set(8));
        (0..ORDER.len()).for_each(|_| assert!(reader.step(&host).is_some()));
        assert_eq!((reader.game.character, reader.ped), (2, Some([8, 1]))); // and not only half a minute later
        reader.watch(&host);
        SHOOTS.set(1);
        reader.watch(&host);
        assert_eq!(reader.game.shots, 1);
    }

    #[test]
    fn the_game_is_read_a_few_values_at_a_time() {
        let host = host();
        let (natives, missing) = Natives::find(&host);
        assert!(missing.is_empty());
        let mut reader = Reader::new(natives);
        // everything once, so that nothing is shown that is not known
        let game = reader.step(&host).unwrap();
        let first = CALLS.replace(0);
        assert!((game.health, game.hour, game.vehicle) == (150, 9, false) && first > 10, "{first} calls");
        HEALTH.set(40);
        HOUR.set(22);
        let mut most = 0;
        let seen: Vec<(i64, i64)> = (0..ORDER.len()).map(|_| {
            let game = reader.step(&host).unwrap();
            most = most.max(CALLS.replace(0));
            (game.health, game.hour)
        }).collect();
        // never more than a handful of calls in one tick; the health follows within two, the clock within a round
        assert!(most <= 6, "{most} calls in one tick");
        assert_eq!((seen[0], seen[3], seen[ORDER.len() - 3], seen[ORDER.len() - 2]), ((150, 9), (40, 9), (40, 9), (40, 22)));
        assert!(reader.slowest.0.contains("::"), "{}", reader.slowest.0);
    }
}
