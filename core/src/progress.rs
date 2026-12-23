//! The player's progress: the game's own 100 % list, out of the statistics it keeps for the saved game.
//!
//! Lines, weights and keys as the PS5's payload PS Export Bridge has them (gta6_stats.c there), where they were
//! compared with what the game shows. The names are those of its values, so that both fill the same sensors.

/// joaat("story000"): whom the story's statistics belong to.
const STORY: u32 = 0x5B5E_EFFE;
/// joaat("totalprogressmade"): how much of a line is done, in percent.
const PERCENT: u32 = 0xD352_6971;

/// A statistic of the game, by the three hashes that name it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stat {
    pub base: u32,
    pub qualifier: u32,
    pub owner: u32,
}

impl Stat {
    /// A fraction, not a whole number.
    pub fn is_float(&self) -> bool {
        self.base == PERCENT
    }
}

/// Names and values, as `Vec` since the game may not tell all.
pub type Progress = Vec<(&'static str, f64)>;

/// The figure a line is part of.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Overall,
    Story,
    Robberies,
    Activities,
    /// It has a counter, which says more.
    Counted,
}
use Part::*;

/// The whole and the 35 lines: the qualifier of each one's percentage, and what it is part of.
const LINES: [(u32, Part); 36] = [
    (0x0000_0000, Overall),
    (0xAE6E_9C22, Story), // story completion
    (0x9CF7_E52D, Counted), // optional tasks, of 100
    (0x3361_65A1, Counted), // gang operations, of 39
    (0xFF8E_60AB, Robberies), // bank jobs
    (0x394A_10CC, Robberies), // payday loan jobs
    (0x03DB_1CA3, Robberies), // smash 'n' grabs
    (0x9FD5_C77F, Robberies), // stick ups
    (0x986F_9D9B, Robberies), // narcotics fenced
    (0x830D_57D1, Robberies), // jewelry fenced
    (0xF210_0F6E, Robberies), // marked bills fenced
    (0x7AEE_1FA5, Robberies), // vaults hit
    (0x45D2_D4C4, Robberies), // vehicles fenced
    (0x064B_814A, Activities), // Kenton sets
    (0x0905_5145, Activities), // collectible card sets
    (0x3854_E2D1, Activities), // WAiNK locations
    (0x3C1F_F692, Activities), // underwater discoveries
    (0xA224_761E, Activities), // magazines, books and comics
    (0xE07D_DDC2, Activities), // meditation spots
    (0x66D7_B9DD, Activities), // cocaine flamingos or unique playlists
    (0x69ED_6ABB, Activities), // the other of the two
    (0x8B41_AF94, Activities), // discovered styles
    (0xD70B_B3FC, Activities), // unique races won
    (0x785B_43AA, Activities), // race challenge gold medals
    (0x3568_F5FE, Activities), // shooting range gold medals
    (0xE922_06E3, Activities), // video games played
    (0xDA95_6BAB, Activities), // pool opponents defeated
    (0xEF2D_00A2, Activities), // mini golf locations
    (0x5768_2BAB, Activities), // basketball hoops
    (0xED95_C41D, Activities), // drone time trials
    (0x0A1A_8FE7, Activities), // stunts
    (0xA1A4_B648, Activities), // challenges
    (0xA49F_352B, Activities), // Bret's target decks
    (0x7FDA_F325, Counted), // base model vehicles, of 200
    (0x7F85_CC27, Counted), // standard issue weapons, of 50
    (0xE759_C3F0, Counted), // animals, of 100
];

/// Counters, as qualifier and base in one, and how many there are. The first five are lines of the list.
const COUNTERS: [(&str, u64, f64); 5] = [
    ("optional_tasks", 0x0000_0000_2494_118A, 100.0),
    ("gang_operations", 0x3361_65A1_66C8_3505, 39.0),
    ("vehicles", 0x2B12_592F_7AFE_7032, 200.0),
    ("weapons", 0x8DC8_C123_7AFE_7032, 50.0),
    ("animals", 0x75FA_4D0C_7AFE_7032, 100.0),
];
/// Milliseconds.
const PLAY_TIME: u64 = 0x0000_0000_FCF3_7417;
/// In all, not what is in the purse.
const MONEY: u64 = 0x0000_0000_D518_8146;

/// The other lines: name, which of `LINES`, how many there are (0: only the percentage is known), the counter
/// (0: none is known) and its owner.
const DETAILS: [(&str, usize, f64, u64, u32); 29] = [
    ("bank_jobs", 4, 22.0, 0xFF8E_60AB_8520_9C63, STORY),
    ("payday_loans", 5, 7.0, 0x394A_10CC_8520_9C63, STORY),
    ("smash_n_grabs", 6, 34.0, 0x03DB_1CA3_8520_9C63, STORY),
    ("stick_ups", 7, 50.0, 0x9FD5_C77F_8520_9C63, STORY),
    ("narcotics_fenced", 8, 100000.0, 0x986F_9D9B_D518_8146, STORY),
    ("jewelry_fenced", 9, 100000.0, 0x830D_57D1_D518_8146, STORY),
    ("marked_bills_fenced", 10, 250000.0, 0xF210_0F6E_D518_8146, STORY),
    ("vaults", 11, 8.0, 0x0000_0000_0690_7D0C, STORY),
    ("vehicles_fenced", 12, 200000.0, 0x45D2_D4C4_D518_8146, STORY),
    ("kenton_sets", 13, 5.0, 0xDC34_099E_845A_CAE3, STORY),
    ("card_sets", 14, 15.0, 0, 0),
    ("waink", 15, 100.0, 0, 0),
    ("underwater", 16, 33.0, 0, 0),
    ("magazines", 17, 30.0, 0, 0),
    ("meditation", 18, 15.0, 0x0000_0000_E07D_DDC2, STORY),
    ("flamingos_or_playlists_1", 19, 0.0, 0, 0),
    ("flamingos_or_playlists_2", 20, 0.0, 0, 0),
    ("styles", 21, 70.0, 0, 0),
    ("races", 22, 30.0, 0x0000_0000_D70B_B3FC, STORY),
    ("race_challenges", 23, 10.0, 0x785B_43AA_523F_038C, STORY),
    ("shooting_ranges", 24, 42.0, 0x0000_0000_3568_F5FE, STORY),
    ("video_games", 25, 4.0, 0x0000_0000_40AF_8ECA, 0xE922_06E3),
    ("pool", 26, 5.0, 0xDA95_6BAB_E635_46FD, STORY),
    ("mini_golf", 27, 2.0, 0x0000_0000_EF2D_00A2, STORY),
    ("hoops", 28, 90.0, 0x5768_2BAB_41F1_4D28, STORY),
    ("drone_trials", 29, 42.0, 0x0000_0000_ED95_C41D, STORY),
    ("stunts", 30, 300.0, 0x0A1A_8FE7_44C9_B543, STORY),
    ("challenges", 31, 70.0, 0x0000_0000_A1A4_B648, STORY),
    ("bret_decks", 32, 15.0, 0x0000_0000_A49F_352B, STORY),
];

fn counter(key: u64, owner: u32) -> Stat {
    Stat { base: key as u32, qualifier: (key >> 32) as u32, owner }
}

/// What to ask the game for. `progress` takes the answers in this order.
pub fn stats() -> Vec<Stat> {
    let lines = LINES.iter().map(|l| Stat { base: PERCENT, qualifier: l.0, owner: STORY });
    let counters = COUNTERS.iter().map(|c| c.1).chain([PLAY_TIME, MONEY]).map(|key| counter(key, STORY));
    let details = DETAILS.iter().filter(|d| d.3 != 0).map(|d| counter(d.3, d.4));
    lines.chain(counters).chain(details).collect()
}

/// The progress out of the answers; None where the game gave none. Empty when a line or its counter is missing:
/// the figures would be wrong.
pub fn progress(answers: &[Option<f64>]) -> Progress {
    let (lines, rest) = answers.split_at_checked(LINES.len()).unwrap_or_default();
    let (counters, rest) = rest.split_at_checked(COUNTERS.len()).unwrap_or_default();
    let ([time, money], mut counted) = (match rest { [time, money, ..] => [*time, *money], _ => return vec![] }, rest[2..].iter());
    let (Some(lines), Some(counters)) = (lines.iter().copied().collect::<Option<Vec<f64>>>(), counters.iter().copied().collect::<Option<Vec<f64>>>()) else { return vec![] };
    // Within a figure every line weighs the same
    let figure = |part: Part| {
        let of: Vec<f64> = LINES.iter().zip(&lines).filter(|(l, _)| l.1 == part).map(|(_, v)| *v).collect();
        of.iter().sum::<f64>() / of.len() as f64
    };
    let mut out: Progress = vec![("overall", lines[0]), ("story", figure(Story)), ("robberies", figure(Robberies)), ("activities", figure(Activities))];
    let counts: Vec<f64> = COUNTERS.iter().zip(counters).map(|(c, v)| v.clamp(0.0, c.2)).collect();
    out.extend(COUNTERS.iter().zip(&counts).map(|(c, v)| (c.0, *v)));
    // From the counters: the percentage of these three has read 0 beside a counter of 17
    out.push(("discovery", (counts[2] / 2.0 + counts[3] * 2.0 + counts[4]) / 3.0));
    out.extend(time.filter(|t| *t > 0.0).map(|t| ("play_time", t / 3.6e6)));
    out.extend(money.map(|m| ("money_earned", m)));
    for (name, line, total, key, _) in DETAILS {
        let percent = lines[line];
        let count = if key == 0 { None } else { counted.next().copied().flatten() };
        // The larger of the two: either has read 0 beside the other, which was right
        out.push((name, if total == 0.0 { percent } else { (percent * total / 100.0).round().max(count.unwrap_or(0.0)).clamp(0.0, total) }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_figures_come_out_as_on_the_ps5() {
        let stats = stats();
        assert_eq!(stats.len(), 36 + 7 + 22);
        assert_eq!((stats.iter().filter(|s| s.is_float()).count(), stats[40]), (36, Stat { base: 0x7AFE_7032, qualifier: 0x75FA_4D0C, owner: STORY }));
        let at = |key: u64| stats.iter().position(|s| *s == counter(key, STORY)).unwrap();
        let mut answers = vec![Some(0.0); stats.len()];
        let mut set = |i: usize, v: f64| answers[i] = Some(v);
        (set(0, 12.12), set(1, 15.84), set(4, 9.0), set(7, 9.0)); // two of the nine robberies
        (set(38, 17.0), set(39, 14.0), set(40, 7.0)); // vehicles, weapons, animals
        (set(at(PLAY_TIME), 11.7 * 3.6e6), set(at(MONEY), 12779.0));
        set(at(0x0A1A_8FE7_44C9_B543), 2.0); // stunts: the counter is there, the percentage is not
        set(25, 75.0); // video games: the other way round
        set(28, 200.0);
        let found = progress(&answers);
        let value = |name: &str| found.iter().find(|p| p.0 == name).map(|p| p.1).unwrap();
        assert_eq!(found.len(), 41);
        assert_eq!([value("overall"), value("story"), value("robberies"), value("vehicles"), value("discovery")], [12.12, 15.84, 2.0, 17.0, 14.5]);
        assert!((value("play_time") - 11.7).abs() < 1e-9);
        assert_eq!([value("money_earned"), value("stunts"), value("video_games"), value("hoops"), value("pool")], [12779.0, 2.0, 3.0, 90.0, 0.0]);
        answers[at(PLAY_TIME)] = None; // not kept: left out, the rest is right all the same
        assert_eq!(progress(&answers).len(), 40);
        answers[3] = None;
        assert!(progress(&answers).is_empty() && progress(&[]).is_empty());
    }
}
