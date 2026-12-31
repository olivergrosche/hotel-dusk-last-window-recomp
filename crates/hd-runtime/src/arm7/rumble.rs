//! The motor of the Rumble Pak in the GBA slot, which both games know. The game only
//! says how often it shall kick and when, and the ARM7 does it. When that happens is up
//! to the game, which has a switch for it in its options.

use super::Reply;
use super::sound::CLOCKS_PER_TICK;
use crate::Memory;
use crate::timers::CLOCKS_PER_LINE;

pub const CHANNEL : u32 = 0x10;

/// Hears of each kick and how strong it is, up to 1.
pub type RumbleOutput = Box<dyn FnMut(f32) + Send>;

/// The game has a pattern of up to so many kicks.
const MOST : u32 = 6;

/// The game (0x020cf09c) makes each time shorter by this many ticks, for the work of
/// the ARM7 in between.
const WORK : i64 = 0x13;

/// The game may push the motor for 1.5 ms at most. The shorter, the weaker is the kick.
const LONGEST : f32 = 1.5 * 523.66 * CLOCKS_PER_TICK as f32;

#[derive(Default)]
pub struct Rumble {
    /// Of each kick: the clocks from its start to the next one, and how strong it is.
    kicks : Vec<(i64, f32)>,
    /// The kick that comes next, and the clocks until then.
    next : usize,
    left : i64,
    /// How often the whole pattern still comes; None is without end.
    rounds : Option<u32>,
    pub output : Option<RumbleOutput>,
}

/// The message is the address of the pattern, or 0 to stop. Nothing is answered.
pub(super) fn answer(mem : &mut Memory, pattern : u32) -> Reply {
    mem.arm7.rumble.kicks.clear();
    if pattern == 0 {
        return Reply::Nothing;
    }
    // The first number counts how often the motor moves, there and back, without the
    // last way back
    let [moves, rest] = [4, 8].map(|at| mem.read32(pattern + at));
    let count = moves.div_ceil(2);
    let rounds = mem.read32(pattern + 0x40);
    if !(1..=MOST).contains(&count) {
        return Reply::Unknown;
    }
    let mut clocks = |at : u32| (mem.read32(at) as i64 + WORK) * CLOCKS_PER_TICK;
    let kicks = (0..count).map(|n| {
        let after = if n + 1 < count { clocks(pattern + 0x24 + n * 4) } else { (rest as i64 + WORK) * CLOCKS_PER_TICK };
        let push = clocks(pattern + 0xC + n * 4);
        (push + after, (push as f32 / LONGEST).min(1.0))
    }).collect();
    let output = mem.arm7.rumble.output.take();
    mem.arm7.rumble = Rumble { kicks, next : 0, left : 0, rounds : (rounds > 0).then_some(rounds), output };
    Reply::Nothing
}

impl Rumble {
    /// Lets the time of a screen line pass.
    pub fn next_line(&mut self) {
        self.left -= CLOCKS_PER_LINE as i64;
        while self.left <= 0 && !self.kicks.is_empty() {
            if self.next == 0 && let Some(rounds) = &mut self.rounds {
                if *rounds == 0 {
                    return self.kicks.clear();
                }
                *rounds -= 1;
            }
            let (time, strength) = self.kicks[self.next];
            self.output.iter_mut().for_each(|output| output(strength));
            self.left += time;
            self.next = (self.next + 1) % self.kicks.len();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

    const PATTERN : u32 = 0x0200_1000;

    /// Two kicks of 1 ms with 2 ms between them, and 5 ms until they come again.
    fn start(rounds : u32) -> (Memory, Arc<AtomicU32>) {
        let mut mem = Memory::default();
        let ticks = |ms : u32| ms * 523 - WORK as u32;
        for (at, value) in [(4, 3), (8, ticks(5)), (0xC, ticks(1)), (0x10, ticks(1)), (0x24, ticks(2)), (0x40, rounds)] {
            mem.write32(PATTERN + at, value);
        }
        let count = Arc::new(AtomicU32::new(0));
        let copy = count.clone();
        mem.arm7.rumble.output = Some(Box::new(move |strength| {
            assert!((0.66..0.67).contains(&strength), "{strength}");
            copy.fetch_add(1, Relaxed);
        }));
        assert_eq!(answer(&mut mem, PATTERN), Reply::Nothing);
        (mem, count)
    }

    /// 1 ms has about 16 lines.
    fn wait(mem : &mut Memory, ms : u32) {
        (0..ms * 157 / 10).for_each(|_| mem.arm7.rumble.next_line());
    }

    #[test]
    fn pattern() {
        let (mut mem, count) = start(2);
        let counts = [1, 1, 2, 4, 2, 50].map(|ms| {
            wait(&mut mem, ms);
            count.load(Relaxed)
        });
        assert_eq!(counts, [1, 1, 2, 2, 3, 4]);
    }

    /// Without a number of rounds it goes on until the game stops it.
    #[test]
    fn stops() {
        let (mut mem, count) = start(0);
        wait(&mut mem, 900);
        assert!((190..=202).contains(&count.load(Relaxed)), "{count:?}");
        answer(&mut mem, 0);
        let before = count.load(Relaxed);
        wait(&mut mem, 100);
        assert_eq!(count.load(Relaxed), before);
    }
}
