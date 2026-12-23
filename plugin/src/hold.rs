//! Keeps the game from acting on buttons while the menu is open. ViceHook keeps keyboard and mouse from
//! the game, but a runner that reads the controller itself passes its buttons on all the same: the D-pad
//! took the phone out. So the game's own actions are switched off, frame by frame, the way a script of the
//! game does it. Walking and driving stay: a car must not lose its driver because a menu is open.
use std::sync::LazyLock;

use crate::vise::Host;

/// The actions of the game's buttons, on foot and in a vehicle, by the names the game has for them. The
/// names under which a vehicle passes the D-pad on were found by CompletionistVI (bigFloofster).
const ACTIONS: [&str; 89] = [
    // looking around: the mouse and the right stick
    "INPUT_LOOK_LR", "INPUT_LOOK_UD", "INPUT_LOOK_LEFT_ONLY", "INPUT_LOOK_RIGHT_ONLY", "INPUT_LOOK_UP_ONLY", "INPUT_LOOK_DOWN_ONLY",
    "INPUT_FRONTEND_PAUSE", "INPUT_FRONTEND_PAUSE_ALTERNATE", "INPUT_FRONTEND_CANCEL",
    "INPUT_PHONE", "INPUT_PHONE_CAMERA", "INPUT_TOGGLE_HOLSTER", "INPUT_OPEN_WHEEL_MENU", "INPUT_OPEN_SATCHEL_MENU", "INPUT_SELECT_WEAPON",
    "INPUT_SELECT_NEXT_WEAPON", "INPUT_SELECT_PREV_WEAPON", "INPUT_WEAPON_WHEEL_NEXT", "INPUT_WEAPON_WHEEL_PREV", "INPUT_WEAPON_SPECIAL",
    "INPUT_WEAPON_SPECIAL_TWO", "INPUT_ATTACK", "INPUT_ATTACK2", "INPUT_AIM", "INPUT_MELEE_ATTACK", "INPUT_MELEE_ATTACK_LIGHT",
    "INPUT_MELEE_ATTACK_HEAVY", "INPUT_MELEE_ATTACK_ALTERNATE", "INPUT_MELEE_BLOCK", "INPUT_JUMP", "INPUT_SPRINT", "INPUT_DUCK", "INPUT_DIVE",
    "INPUT_COVER", "INPUT_RELOAD", "INPUT_ENTER", "INPUT_CONTEXT", "INPUT_CONTEXT_SECONDARY", "INPUT_TALK", "INPUT_DETONATE",
    "INPUT_THROW_GRENADE", "INPUT_INTERACTION_MENU", "INPUT_CHARACTER_WHEEL", "INPUT_SPECIAL_ABILITY", "INPUT_LOOK_BEHIND", "INPUT_HUD_SPECIAL",
    "INPUT_MAP_POI", "INPUT_INTERACT_LOCKON", "INPUT_INTERACT_OPTION1", "INPUT_INTERACT_OPTION2", "INPUT_LOOT", "INPUT_PICKUP",
    "INPUT_QUICK_USE_ITEM", "INPUT_REVEAL_HUD", "INPUT_PLAYER_MENU", "INPUT_EMOTE_ACTION", "INPUT_EMOTE_GREET", "INPUT_WHISTLE",
    "INPUT_CAMERA_SWITCH", "INPUT_SWITCH_SHOULDER", "INPUT_NEXT_CAMERA", "INPUT_PHOTO_MODE", "INPUT_ON_FOOT_RADIO_ON_OFF", "INPUT_ON_FOOT_NEXT_RADIO",
    "INPUT_QUICK_THROW_AIM", "INPUT_ACCURATE_AIM", "INPUT_MELEE_ATTACK_COMBO", "INPUT_MELEE_GRAPPLE", "INPUT_MELEE_COUNTER",
    // in a vehicle
    "INPUT_VEH_AIM", "INPUT_VEH_ATTACK", "INPUT_VEH_ATTACK2", "INPUT_VEH_ROOF", "INPUT_VEH_GRAPPLING_HOOK", "INPUT_VEH_SHUFFLE",
    "INPUT_VEH_DROP_PROJECTILE", "INPUT_VEH_HEADLIGHT", "INPUT_VEH_PASSENGER_AIM", "INPUT_VEH_PASSENGER_ATTACK", "INPUT_VEH_LOOK_BEHIND",
    "INPUT_VEH_EXIT", "INPUT_VEH_HORN", "INPUT_VEH_RADIO_WHEEL", "INPUT_VEH_NEXT_RADIO", "INPUT_VEH_PREV_RADIO", "INPUT_VEH_CIN_CAM",
    "INPUT_VEH_SELECT_NEXT_WEAPON", "INPUT_VEH_SELECT_PREV_WEAPON", "INPUT_VEH_DUCK",
];

static HASHES: LazyLock<Vec<u64>> = LazyLock::new(|| ACTIONS.iter().map(|name| u64::from(joaat(name))).collect());

/// The game's hash of a name: Jenkins' one-at-a-time, of the lower-case letters.
pub fn joaat(text: &str) -> u32 {
    let mut hash = 0u32;
    for byte in text.bytes() {
        hash = hash.wrapping_add(u32::from(byte.to_ascii_lowercase()));
        hash = hash.wrapping_add(hash << 10);
        hash ^= hash >> 6;
    }
    hash = hash.wrapping_add(hash << 3);
    hash ^= hash >> 11;
    hash.wrapping_add(hash << 15)
}

/// For this frame. `disable` is PAD::DISABLE_CONTROL_ACTION: pad, action, and whether what belongs to it
/// goes too. Only on the tick thread.
pub fn actions(host: &Host, disable: u64) {
    for hash in HASHES.iter() {
        let _ = host.call(disable, &[0, *hash, 0]);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_are_hashed_as_the_game_does() {
        assert_eq!((super::joaat("adder"), super::joaat("ADDER"), super::joaat("")), (0xB779_A091, 0xB779_A091, 0));
        let mut all = super::HASHES.clone();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), super::ACTIONS.len()); // no name twice
    }
}
