//! Reads the player's progress out of the game's statistics, a few at a time. Only on the tick thread.
use std::time::{Duration, Instant};

use vice_lights_core::progress::{Progress, Stat, progress, stats};

use crate::vise::Host;

/// The progress changes seldom.
const EVERY: Duration = Duration::from_secs(60);
/// Asked for in one tick: all at once would be 65 calls.
const AT_ONCE: usize = 4;

pub struct Stats {
    fraction: Option<u64>,
    whole: Option<u64>,
    list: Vec<Stat>,
    answers: Vec<Option<f64>>,
    done: Option<Instant>,
    /// How often all of it was read.
    pub rounds: u32,
}

/// As the game wants its place in memory.
#[repr(C, align(16))]
struct Id([u32; 8]);
#[repr(C, align(16))]
struct Answer(u64);

impl Stats {
    pub fn new(host: &Host) -> Self {
        Self { fraction: host.native("STATS::STAT_ID_GET_FLOAT"), whole: host.native("STATS::STAT_ID_GET_INT"), list: stats(), answers: vec![], done: None, rounds: 0 }
    }

    /// Another saved game may be there next: all is read again then.
    pub fn forget(&mut self) {
        self.answers.clear();
        self.done = None;
    }

    /// Reads the next few. The progress once all are read, then nothing for a minute.
    pub fn step(&mut self, host: &Host) -> Option<Progress> {
        if self.done.is_some_and(|at| at.elapsed() < EVERY) {
            return None;
        }
        for stat in self.list.iter().skip(self.answers.len()).take(AT_ONCE) {
            self.answers.push(self.read(*stat, host));
        }
        if self.answers.len() < self.list.len() {
            return None;
        }
        self.done = Some(Instant::now());
        self.rounds += 1;
        Some(progress(&std::mem::take(&mut self.answers)))
    }

    fn read(&self, stat: Stat, host: &Host) -> Option<f64> {
        let id = Id([stat.base, stat.qualifier, stat.owner, 0, 0, 0, 0, 0]);
        let mut answer = Answer(0);
        let kept = host.call(if stat.is_float() { self.fraction } else { self.whole }?, &[&raw const id as u64, &raw mut answer as u64]);
        // The game wrote it, which the compiler cannot know
        let value = unsafe { (&raw const answer.0).read_volatile() };
        if kept.ok()?[0] as u32 == 0 {
            return None;
        }
        if stat.is_float() { Some(f64::from(f32::from_bits(value as u32))).filter(|v| v.is_finite()) } else { Some(value as f64) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read::tests::host;

    #[test]
    fn a_few_at_a_time_and_then_a_rest() {
        let host = host(); // it keeps none of them
        let mut stats = Stats::new(&host);
        let ticks = 1 + (0..).take_while(|_| stats.step(&host).is_none()).count();
        assert_eq!(ticks, stats.list.len().div_ceil(AT_ONCE));
        assert!(stats.step(&host).is_none() && stats.answers.is_empty());
        stats.done = Instant::now().checked_sub(EVERY);
        stats.step(&host);
        assert_eq!(stats.answers.len(), AT_ONCE);
        stats.done = Some(Instant::now());
        stats.forget();
        assert!(stats.answers.is_empty());
        stats.step(&host);
        assert_eq!(stats.answers.len(), AT_ONCE); // at once, not a minute later
    }
}
