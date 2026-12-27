//! Notices what the player has reached, for the achievements of RecompLauncher.
//!
//! The game keeps its story in one place in memory: the chapter, the things in
//! the bag, the puzzles that are solved. Here it is compared with what it was
//! one picture earlier. Which event is worth an achievement, and how many points,
//! is not decided here but by the list that the launcher has; `docs/achievements.json`
//! is our copy of it.

use crate::{Cpu, Memory};

/// What the launcher gets to know. Source: RecompAchievements, docs/SPEC.md,
/// "The channel".
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Message {
    /// Something was reached.
    Event(&'static str),
    SaveLoaded,
    /// From now on the game is easier than it was made.
    Casual(&'static str),
}

/// Gets the messages, with the number of the picture.
pub type Output = Box<dyn FnMut(Message, u32) + Send>;

/// Where the game keeps the story.
const STORY : u32 = 0x0211_3694;
/// 0 is the first chapter.
const CHAPTER : u32 = STORY;
/// One byte for each thing, 0 if the player never had it or gave it away
/// (0x02099994).
const THINGS : u32 = STORY + 0x9D;
/// One bit for each puzzle; the first one is process number 24 (0x02027e70).
const SOLVED : u32 = STORY + 0x872;
const FIRST_PUZZLE : u32 = 24;
/// The player lost and chose "Try Again" (0x0209a7b8).
const LOST : u32 = STORY + 0x137C;
/// The player saw the end (0x0209a724).
const FINISHED : u32 = STORY + 0x137E;
/// The story is played again with a save from after the end (0x0209a748).
const SECOND_TIME : u32 = STORY + 0x137F;

const CHAPTERS : [&str; 9] = [
    "chapter_1_done",
    "chapter_2_done",
    "chapter_3_done",
    "chapter_4_done",
    "chapter_5_done",
    "chapter_6_done",
    "chapter_7_done",
    "chapter_8_done",
    "chapter_9_done",
];

/// Puzzles by the numbers of their processes. All of them have to be solved.
const PUZZLES : [(&[u32], &str); 9] = [
    (&[25], "card_signed"),
    (&[40], "jigsaw_solved"),
    (&[41], "breaker_solved"),
    (&[44], "bowling_played"),
    (&[45], "cassette_fixed"),
    (&[53, 54], "matches_solved"),
    (&[58], "jukebox_played"),
    (&[63], "guest_saved"),
    (&[91], "cipher_solved"),
];

/// Things by their number. The machine has another prize the second time.
const FOUND : [(u32, &str); 3] = [(0x4E, "prize_won"), (0x4F, "prize_won"), (0x51, "treasure_found")];

/// The parts of the story that matter here.
#[derive(Clone, Default)]
struct Story {
    chapter : u16,
    solved : [bool; PUZZLES.len()],
    found : [bool; FOUND.len()],
    finished : bool,
    lost : bool,
    second_time : bool,
}

impl Story {
    fn read(mem : &mut Memory) -> Story {
        Story {
            chapter : mem.read16(CHAPTER),
            solved : PUZZLES.map(|(numbers, _)| numbers.iter().all(|number| {
                let bit = number - FIRST_PUZZLE;
                mem.read8(SOLVED + bit / 8) >> (bit % 8) & 1 != 0
            })),
            found : FOUND.map(|(number, _)| mem.read8(THINGS + number) != 0),
            finished : mem.read8(FINISHED) != 0,
            lost : mem.read8(LOST) != 0,
            second_time : mem.read8(SECOND_TIME) != 0,
        }
    }

    /// What happened since `before`.
    fn events(&self, before : &Story) -> Vec<&'static str> {
        let mut events = Vec::new();
        if self.chapter == before.chapter + 1 {
            events.extend(CHAPTERS.get(before.chapter as usize));
        }
        events.extend((0..PUZZLES.len()).filter(|n| self.solved[*n] && !before.solved[*n]).map(|n| PUZZLES[n].1));
        events.extend((0..FOUND.len()).filter(|n| self.found[*n] && !before.found[*n]).map(|n| FOUND[n].1));
        if self.finished && !before.finished {
            events.push("story_done");
            if self.second_time {
                events.push("story_done_again");
            }
            if !self.lost {
                events.push("never_lost");
            }
        }
        events
    }
}

#[derive(Default)]
pub struct Achievements {
    /// None if the launcher did not start the program. Then nothing is done.
    pub output : Option<Output>,
    before : Story,
    /// The story comes from a save, so nothing in it was reached just now.
    is_loaded : bool,
    was_fast : bool,
    was_skipped : bool,
}

/// The game puts the story of a save into its place.
#[unsafe(no_mangle)]
unsafe extern "C" fn save_loaded(_ : *const Cpu, mem : *mut Memory) {
    unsafe { (*mem).achievements.is_loaded = true };
}

/// Once for each picture.
pub fn look(mem : &mut Memory) {
    if mem.achievements.output.is_none() {
        return;
    }
    let (story, is_fast, frame) = (Story::read(mem), mem.video.input.fast, mem.io.frame);
    let (this, skipped) = (&mut mem.achievements, &mem.puzzle.skipped);
    let mut messages = Vec::new();
    if is_fast && !std::mem::replace(&mut this.was_fast, true) {
        messages.push(Message::Casual("speedhack"));
    }
    if !skipped.is_empty() && !std::mem::replace(&mut this.was_skipped, true) {
        messages.push(Message::Casual("skipped_puzzle"));
    }
    if std::mem::take(&mut this.is_loaded) {
        messages.push(Message::SaveLoaded);
    } else {
        // Whoever skips a puzzle did not solve it, but for the game it looks the same
        let was_skipped = |event : &str| PUZZLES.iter().any(|(numbers, name)| *name == event && numbers.iter().any(|number| skipped.contains(number)));
        messages.extend(story.events(&this.before).into_iter().filter(|event| !was_skipped(event)).map(Message::Event));
    }
    this.before = story;
    if let Some(output) = &mut this.output {
        messages.into_iter().for_each(|message| output(message, frame));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::sync::{Arc, Mutex};

    type Messages = Arc<Mutex<Vec<Message>>>;

    /// A game that writes its messages into the list.
    fn game() -> (Memory, Messages) {
        let (mut mem, messages) = (Memory::default(), Messages::default());
        let list = messages.clone();
        mem.achievements.output = Some(Box::new(move |message, _| list.lock().unwrap().push(message)));
        look(&mut mem);
        (mem, messages)
    }

    /// The next picture, and what the launcher gets to know because of it.
    fn picture(mem : &mut Memory, messages : &Messages) -> Vec<Message> {
        look(mem);
        std::mem::take(&mut messages.lock().unwrap())
    }

    fn solve(mem : &mut Memory, puzzle : u32) {
        let (addr, bit) = (SOLVED + (puzzle - FIRST_PUZZLE) / 8, (puzzle - FIRST_PUZZLE) % 8);
        let bits = mem.read8(addr) | 1 << bit;
        mem.write8(addr, bits);
    }

    /// Everything is told once, when it happens.
    #[test]
    fn told_once() {
        let (mut mem, messages) = game();
        solve(&mut mem, 41);
        assert_eq!(picture(&mut mem, &messages), [Message::Event("breaker_solved")]);
        mem.write16(CHAPTER, 1);
        mem.write8(THINGS + 0x4E, 1);
        assert_eq!(picture(&mut mem, &messages), [Message::Event("chapter_1_done"), Message::Event("prize_won")]);
        assert_eq!(picture(&mut mem, &messages), []);
    }

    /// The match puzzles count together, in any order.
    #[test]
    fn both_match_puzzles() {
        let (mut mem, messages) = game();
        solve(&mut mem, 54);
        assert_eq!(picture(&mut mem, &messages), []);
        solve(&mut mem, 53);
        assert_eq!(picture(&mut mem, &messages), [Message::Event("matches_solved")]);
    }

    /// The end, with the ways to get there.
    #[test]
    fn the_end() {
        for (lost, second_time, more) in [(0, 0, &["never_lost"][..]), (1, 0, &[]), (1, 1, &["story_done_again"])] {
            let (mut mem, messages) = game();
            mem.write8(LOST, lost);
            mem.write8(SECOND_TIME, second_time);
            mem.write8(FINISHED, 1);
            let expected : Vec<_> = ["story_done"].iter().chain(more).map(|name| Message::Event(name)).collect();
            assert_eq!(picture(&mut mem, &messages), expected);
        }
    }

    /// What a save already has was not reached now, but what comes after it is.
    #[test]
    fn saves_are_no_success() {
        let (mut mem, messages) = game();
        unsafe { save_loaded(&Cpu::default(), &mut mem) };
        mem.write16(CHAPTER, 4);
        solve(&mut mem, 40);
        assert_eq!(picture(&mut mem, &messages), [Message::SaveLoaded]);
        mem.write16(CHAPTER, 5);
        assert_eq!(picture(&mut mem, &messages), [Message::Event("chapter_5_done")]);
    }

    /// A skipped puzzle does not count; others still do.
    #[test]
    fn skipped_puzzle() {
        let (mut mem, messages) = game();
        mem.puzzle.skipped.insert(53);
        solve(&mut mem, 53);
        assert_eq!(picture(&mut mem, &messages), [Message::Casual("skipped_puzzle")]);
        solve(&mut mem, 54);
        solve(&mut mem, 41);
        assert_eq!(picture(&mut mem, &messages), [Message::Event("breaker_solved")]);
    }

    /// The launcher hears about fast forward only once.
    #[test]
    fn fast_forward() {
        let (mut mem, messages) = game();
        mem.video.input.fast = true;
        assert_eq!(picture(&mut mem, &messages), [Message::Casual("speedhack")]);
        assert_eq!(picture(&mut mem, &messages), []);
    }

    /// Whoever writes the list needs the names of all events, and no others.
    #[test]
    fn the_list_has_the_same_events() {
        let list = include_str!("../../../docs/achievements.json");
        let listed : BTreeSet<&str> = list.split("\"event\": \"").skip(1).filter_map(|rest| rest.split('"').next()).collect();
        let mut all = BTreeSet::from(CHAPTERS);
        all.extend(PUZZLES.iter().map(|(_, name)| name).chain(FOUND.iter().map(|(_, name)| name)));
        all.extend(["story_done", "story_done_again", "never_lost"]);
        assert_eq!(listed, all);
    }
}
