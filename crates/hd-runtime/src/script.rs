//! Listens to the scripts of Last Window.
//!
//! Its story and its puzzles are no machine code but scripts, which the game
//! runs itself (interpreter at 0x01ffb99c). When a script calls a function, the
//! runtime looks at its name: so it gets to know what the people say, and that a
//! puzzle is open. A puzzle that is skipped is ended with the function `TrickEnd`,
//! which the scripts of the puzzles call themselves when the player has solved it.

use crate::dialogue::{self, Saying};
use crate::puzzle::SkipButton;
use crate::{Cpu, Memory, walk};
use std::sync::atomic::Ordering::Relaxed;

// What the values on the stack of a script are. They have two words: this and the
// number, or the number of the string, array or object
const NUMBER : u32 = 0;
const STRING : u32 = 1;
const OBJECT : u32 = 3;

// Tables of pointers to all strings and objects, and where the letters are
const STRINGS : u32 = 0x0215_E73C;
const OBJECTS : u32 = 0x027E_06A0;
const LETTERS : u32 = 0x0209_FB98;
/// No text in the game is longer.
const MAX_LENGTH : u32 = 1024;

/// In the frame of the interpreter: its table of the strings of a class.
const NAMES : u32 = 0x18;

// The class NT_cBase, from which all puzzles come. It calls LOCAL_TASK in every
// picture and FINALIZE when a puzzle is over
const LOCAL_TASK : (u16, &str) = (84, "localTrickTask");
const FINALIZE : (u16, &str) = (76, "trickFinalize");
const TRICK_END : (u16, &str) = (171, "TrickEnd");
/// The first argument of `TrickEnd`: with the light and the sound for a solved puzzle.
const SUCCESS : u32 = 1;
/// All the coins in the bottle of puzzle 14.
const COINS : u32 = 5;
/// `m_clearflg` as long as a puzzle is not over.
const OPEN : u32 = u32::MAX;

/// With which result the story goes on as if the player had solved this puzzle.
/// None for scenes without a solution (the bag, the slot machine, the jukebox, the
/// television, films) and unknown ones.
fn solved(name : &str, tuning : Option<u32>) -> Option<u32> {
    let number : u32 = name.strip_prefix("TRICK_")?.parse().ok()?;
    match number {
        // The radio wants something else each time
        44 => match tuning? {
            0 | 1 => Some(1),
            3 => Some(3),
            _ => None,
        },
        56 => Some(2),
        1 | 3 | 6 | 8 | 9 | 14 | 15 | 16 | 18..=21 | 23 | 27 | 29 | 30 | 34 | 35 | 45 | 47 | 48 | 51 | 52 | 54 | 59 | 68 | 69 => Some(1),
        71 | 72 | 74 | 79 | 84 | 88 | 95 | 97 | 99 | 101..=103 => Some(1),
        _ => None,
    }
}

/// The names on the plates, by the number of the person. The others have none.
fn plate(person : u32) -> Option<&'static str> {
    const PLATES : [&str; 17] = [
        "???", "Kyle", "Ed", "Rachel", "Mila", "Sidney", "Claire", "Frank", "Tony", "Dylan", "Betty", "Charles", "Marie", "Will", "Margaret",
        "Rex", "Jeanie",
    ];
    PLATES.get(person as usize).copied()
}

#[derive(Default)]
pub struct Script {
    /// The person whose name is on the plate of the next box.
    person : Option<u32>,
    /// A box is being filled. Its text is known when the numbers in it are.
    fills : bool,
    /// Whether the game divides words at the end of a line. The English texts only
    /// have a hyphen there if the word always has one.
    pub divides_words : bool,
    /// Where a call was changed, and what was there.
    changed : Option<(u32, u32)>,
}

/// A word, or None where no memory is: a script may have empty places.
fn word(mem : &mut Memory, addr : u32) -> Option<u32> {
    let is_memory = matches!(addr, 0x01FF_8000..0x0240_0000 | 0x027E_0000..0x027E_4000);
    (is_memory && addr % 4 == 0).then(|| mem.read32(addr))
}

/// What a counted pointer at this place points to.
fn target(mem : &mut Memory, addr : u32) -> Option<u32> {
    let counted = word(mem, addr)?;
    word(mem, counted).filter(|addr| *addr != 0)
}

fn string(mem : &mut Memory, id : u32) -> Option<Vec<u8>> {
    let part = target(mem, STRINGS + (id >> 16) * 4)?;
    let place = word(mem, part + (id & 0xFFFF) * 4)?;
    if place == 0 {
        return Some(Vec::new());
    }
    // Before the letters: a count, the length and a number to compare quickly
    let start = target(mem, LETTERS)? + 8 + place + 8;
    word(mem, start & !3)?;
    Some((start..start + MAX_LENGTH).map(|at| mem.read8(at)).take_while(|byte| *byte != 0).collect())
}

fn is_string(mem : &mut Memory, id : u32, text : &str) -> bool {
    string(mem, id).is_some_and(|string| string == text.as_bytes())
}

/// Where a member of the object at `object` is: its kind, and then its value.
fn place(mem : &mut Memory, object : u32, name : &str) -> Option<u32> {
    let (count, names, values) = (word(mem, object + 0x4C)?, target(mem, object + 0x50)?, target(mem, object + 0x54)?);
    let at = (0..count.min(500)).find(|n| word(mem, names + n * 4).is_some_and(|id| is_string(mem, id, name)))?;
    word(mem, values + at * 8 + 4).map(|_| values + at * 8)
}

/// The kind and value of a member.
fn member(mem : &mut Memory, object : u32, name : &str) -> Option<[u32; 2]> {
    place(mem, object, name).map(|at| [mem.read32(at), mem.read32(at + 4)])
}

fn number(mem : &mut Memory, object : u32, name : &str) -> Option<u32> {
    member(mem, object, name).filter(|[kind, _]| *kind == NUMBER).map(|[_, value]| value)
}

/// The result with which this puzzle can be skipped now. Not before its first scene
/// has begun, and not while the notebook lies on top: then its icons are asleep.
fn can_be_skipped(mem : &mut Memory, object : u32) -> Option<u32> {
    let name = word(mem, object + 0xC)?;
    let name = String::from_utf8(string(mem, name)?).ok()?;
    let result = solved(&name, number(mem, object, "m_tuningMode"))?;
    let is_open = number(mem, object, "m_clearflg")? == OPEN && number(mem, object, "m_nowScene")? != OPEN;
    let [kind, icons] = member(mem, object, "m_quest")?;
    let icons = target(mem, OBJECTS + icons * 4)?;
    let is_awake = kind == OBJECT && number(mem, icons, "m_iconTaskEnd")? != 0;
    (is_open && is_awake).then_some(result)
}

/// The words of an instruction that calls a function: its name and how many
/// arguments it has. They need not be aligned.
fn call(mem : &mut Memory, addr : u32) -> (u16, u16) {
    let mut half = |at : u32| u16::from_le_bytes([mem.read8(at), mem.read8(at + 1)]);
    (half(addr), half(addr + 2))
}

fn write_call(mem : &mut Memory, addr : u32, call : u32) {
    for (n, byte) in call.to_le_bytes().into_iter().enumerate() {
        mem.write8(addr + n as u32, byte);
    }
}

fn is_called(cpu : &Cpu, mem : &mut Memory, name : u16, text : &str) -> bool {
    let table = mem.read32(cpu.r[13] + NAMES);
    word(mem, table + name as u32 * 4).is_some_and(|id| is_string(mem, id, text))
}

/// A script calls a function of its own object, which is at R10. R6 is the end of
/// the stack, with the arguments below it, and R2 points into the instruction.
#[unsafe(no_mangle)]
unsafe extern "C" fn script_calls_own(cpu : *mut Cpu, mem : *mut Memory) {
    let (cpu, mem) = unsafe { (&mut *cpu, &mut *mem) };
    if let Some((addr, before)) = mem.script.changed.take() {
        write_call(mem, addr, before);
    }
    match call(mem, cpu.r[2]) {
        (name, 0) if name == LOCAL_TASK.0 && is_called(cpu, mem, name, LOCAL_TASK.1) => skip(cpu, mem),
        (name, 0) if name == FINALIZE.0 && is_called(cpu, mem, name, FINALIZE.1) => {
            let SkipButton { enabled, pressed } = &*mem.puzzle.button;
            enabled.store(false, Relaxed);
            pressed.store(false, Relaxed);
        }
        (name, 3) if is_called(cpu, mem, name, "createWindowAndSetChar") => mem.script.person = Some(mem.read32(cpu.r[6] - 4)),
        (name, 3) if is_called(cpu, mem, name, "talk2Message") => mem.script.fills = true,
        _ => {}
    }
}

/// A puzzle is open. If the player skips it, the call becomes one of `TrickEnd`.
fn skip(cpu : &mut Cpu, mem : &mut Memory) {
    let result = can_be_skipped(mem, cpu.r[10]).filter(|_| is_called(cpu, mem, TRICK_END.0, TRICK_END.1));
    let pressed = mem.puzzle.button.pressed.swap(false, Relaxed);
    mem.puzzle.button.enabled.store(result.is_some() && !pressed, Relaxed);
    if let Some(result) = result.filter(|_| pressed) {
        // Kyle says afterwards how many coins fell out of the bottle
        if let Some(coins) = place(mem, cpu.r[10], "m_coinCount") {
            mem.write32(coins + 4, COINS);
        }
        for value in [NUMBER, SUCCESS, NUMBER, result] {
            mem.write32(cpu.r[6], value);
            cpu.r[6] += 4;
        }
        // The next call puts it right again
        mem.script.changed = Some((cpu.r[2], LOCAL_TASK.0 as u32));
        write_call(mem, cpu.r[2], TRICK_END.0 as u32 | 2 << 16);
    }
}

/// A script calls a function of an object in a local variable. The text of a box is
/// complete when the game looks for its pages.
#[unsafe(no_mangle)]
unsafe extern "C" fn script_calls_other(cpu : *const Cpu, mem : *mut Memory) {
    let (cpu, mem) = unsafe { (&*cpu, &mut *mem) };
    // The number of the variable comes first
    let (name, count) = call(mem, cpu.r[2] + 1);
    walk::script_calls(cpu, mem, count, |mem, text| is_called(cpu, mem, name, text));
    if !mem.script.fills {
        return;
    }
    if count == 1 && mem.read32(cpu.r[6] - 8) == STRING && is_called(cpu, mem, name, "checkPRMessage") {
        let person = mem.script.person.take();
        mem.script.fills = false;
        let text = mem.read32(cpu.r[6] - 4);
        let text = string(mem, text).unwrap_or_default();
        if let Some(saying) = saying(&String::from_utf8_lossy(&text), person, mem.script.divides_words) {
            dialogue::keep(mem, saying);
        }
    }
}

/// A box of the person, or of the narrator. None if there is nothing in it.
fn saying(text : &str, person : Option<u32>, divides_words : bool) -> Option<Saying> {
    let mut words = String::new();
    // Kyle's thoughts are blue
    let thought = text.trim_start().starts_with("<C8>");
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        words.push_str(&rest[..start]);
        rest = &rest[start..];
        let Some(end) = rest.find('>') else { break };
        match &rest[1..end] {
            "BR" | "PR" => words.push('\n'),
            tag if is_tag(tag) => {}
            _ => words.push_str(&rest[..=end]),
        }
        rest = &rest[end + 1..];
    }
    words.push_str(rest);
    let mut text = String::new();
    for line in words.lines().map(str::trim).filter(|line| !line.is_empty()) {
        // The rest of a word that was divided at the end of the line before
        if !text.is_empty() && !(text.ends_with(|c : char| c == '-') && text.chars().rev().nth(1).is_some_and(char::is_alphabetic)) {
            text.push(' ');
        } else if line.starts_with(char::is_lowercase) && divides_words {
            text.pop();
        }
        text.push_str(line);
    }
    (!text.is_empty()).then(|| Saying { speaker : person.and_then(plate), thought, text })
}

/// Colours are C and a digit, and pauses SP and two.
fn is_tag(tag : &str) -> bool {
    let number = tag.strip_prefix("SP").or(tag.strip_prefix(['C', 'c'])).unwrap_or("x");
    tag == "L" || !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE : u32 = 0x0200_1000;
    const TABLE : u32 = 0x0200_2000;
    const STACK : u32 = 0x0200_3000;
    const FRAME : u32 = 0x0200_4000;
    const PUZZLE : u32 = 0x0200_5000;
    const ICONS : u32 = 0x0200_5100;

    /// Memory with counted pointers, strings and objects as the game has them.
    struct Game {
        cpu : Cpu,
        mem : Memory,
        free : u32,
        strings : u32,
        letters : u32,
    }

    impl Game {
        fn new() -> Game {
            let mut mem = Memory::default();
            mem.dtcm_base = Some(0x027E_0000);
            for (pointer, target) in [(STRINGS, 0x0201_0000), (LETTERS, 0x0202_0000)] {
                mem.write32(pointer, 0x0203_0000 + pointer % 0x1000);
                mem.write32(0x0203_0000 + pointer % 0x1000, target);
            }
            let mut cpu = Cpu::default();
            (cpu.r[2], cpu.r[6], cpu.r[10], cpu.r[13]) = (CODE, STACK, PUZZLE, FRAME);
            mem.write32(FRAME + NAMES, TABLE);
            Game { cpu, mem, free : 0x0204_0000, strings : 0, letters : 4 }
        }

        fn string(&mut self, text : &str) -> u32 {
            self.strings += 1;
            self.mem.write32(0x0201_0000 + self.strings * 4, self.letters);
            for (n, byte) in text.bytes().chain([0]).enumerate() {
                self.mem.write8(0x0202_0000 + 16 + self.letters + n as u32, byte);
            }
            self.letters += (text.len() as u32 + 12) & !3;
            self.strings
        }

        /// A counted pointer at `at` to new memory.
        fn point(&mut self, at : u32) -> u32 {
            self.free += 0x100;
            self.mem.write32(at, self.free);
            self.mem.write32(self.free, self.free + 0x10);
            self.free + 0x10
        }

        fn object(&mut self, at : u32, name : &str, members : &[(&str, u32, u32)]) {
            let name = self.string(name);
            self.mem.write32(at + 0xC, name);
            self.mem.write32(at + 0x4C, members.len() as u32);
            let (names, values) = (self.point(at + 0x50), self.point(at + 0x54));
            for (n, (name, kind, value)) in members.iter().enumerate() {
                let (n, name) = (n as u32, self.string(name));
                self.mem.write32(names + n * 4, name);
                self.mem.write32(values + n * 8, *kind);
                self.mem.write32(values + n * 8 + 4, *value);
            }
        }

        /// An open puzzle, whose script is about to call LOCAL_TASK.
        fn puzzle(name : &str, state : u32, icons : u32) -> Game {
            let mut game = Game::new();
            let members = [("m_clearflg", NUMBER, state), ("m_nowScene", NUMBER, 0), ("m_quest", OBJECT, 5), ("m_tuningMode", NUMBER, 3), ("m_coinCount", NUMBER, 2)];
            game.object(PUZZLE, name, &members);
            game.object(ICONS, "Question", &[("m_iconTaskEnd", NUMBER, icons)]);
            game.mem.write32(OBJECTS + 5 * 4, 0x0204_F000);
            game.mem.write32(0x0204_F000, ICONS);
            for (number, name) in [LOCAL_TASK, FINALIZE, TRICK_END] {
                let id = game.string(name);
                game.mem.write32(TABLE + number as u32 * 4, id);
            }
            game.calls(LOCAL_TASK.0, 0);
            game
        }

        fn calls(&mut self, name : u16, count : u16) {
            write_call(&mut self.mem, CODE + 1, name as u32 | (count as u32) << 16);
            self.cpu.r[2] = CODE + 1;
            unsafe { script_calls_own(&mut self.cpu, &mut self.mem) };
        }

        fn can_skip(&self) -> bool {
            self.mem.puzzle.button.enabled.load(Relaxed)
        }
    }

    /// The call becomes `TrickEnd(1, 1)`, and the script is put right at the next one.
    #[test]
    fn skipped_like_solved() {
        let mut game = Game::puzzle("TRICK_003", OPEN, 1);
        assert!(game.can_skip());
        game.mem.puzzle.button.pressed.store(true, Relaxed);
        game.calls(LOCAL_TASK.0, 0);
        assert_eq!(call(&mut game.mem, CODE + 1), (TRICK_END.0, 2));
        assert_eq!([0, 4, 8, 12].map(|at| game.mem.read32(STACK + at)), [NUMBER, SUCCESS, NUMBER, 1]);
        assert_eq!((game.cpu.r[6], number(&mut game.mem, PUZZLE, "m_coinCount")), (STACK + 16, Some(COINS)));
        assert!(!game.can_skip());
        game.cpu.r[2] = 0x0200_1100;
        unsafe { script_calls_own(&mut game.cpu, &mut game.mem) };
        assert_eq!(call(&mut game.mem, CODE + 1), (LOCAL_TASK.0, 0));
    }

    /// Nothing to skip: a scene without a solution, a puzzle that is over, and one
    /// under the notebook. The button is not remembered for later.
    #[test]
    fn nothing_to_skip() {
        for (name, state, icons) in [("TRICK_004", OPEN, 1), ("Trick", OPEN, 1), ("TRICK_003", 1, 1), ("TRICK_003", OPEN, 0)] {
            let mut game = Game::puzzle(name, state, icons);
            assert!(!game.can_skip(), "{name}");
            game.mem.puzzle.button.pressed.store(true, Relaxed);
            game.calls(LOCAL_TASK.0, 0);
            assert_eq!((game.cpu.r[6], game.mem.puzzle.button.pressed.load(Relaxed)), (STACK, false), "{name}");
        }
        let mut game = Game::puzzle("TRICK_003", OPEN, 1);
        game.calls(FINALIZE.0, 0);
        assert!(!game.can_skip());
    }

    /// The story knows these results as solved.
    #[test]
    fn results() {
        assert_eq!([Some(0), Some(1), Some(2), Some(3), None].map(|mode| solved("TRICK_044", mode)), [Some(1), Some(1), None, Some(3), None]);
        assert_eq!(["TRICK_056", "TRICK_101", "TRICK_002", "TRICK_106"].map(|name| solved(name, None)), [Some(2), Some(1), None, None]);
    }

    /// A box with a name, and one of the narrator.
    #[test]
    fn a_box_is_kept() {
        let mut game = Game::new();
        for (n, name) in ["createWindowAndSetChar", "talk2Message", "checkPRMessage"].into_iter().enumerate() {
            let id = game.string(name);
            game.mem.write32(TABLE + n as u32 * 4, id);
        }
        let text = game.string("<C2>Hallo,<BR>Kyle!");
        for has_name in [true, false] {
            if has_name {
                game.mem.write32(STACK - 4, 8);
                game.calls(0, 3);
            }
            game.calls(1, 3);
            game.mem.write32(STACK - 8, STRING);
            game.mem.write32(STACK - 4, text);
            write_call(&mut game.mem, CODE + 2, 2 | 1 << 16);
            unsafe { script_calls_other(&game.cpu, &mut game.mem) };
        }
        let log = game.mem.dialogue.lock().unwrap();
        assert_eq!(log.iter().map(|one| (one.speaker, one.text.as_str())).collect::<Vec<_>>(), [(Some("Tony"), "Hallo, Kyle!"), (None, "Hallo, Kyle!")]);
    }

    /// Lines are joined, words that were divided become whole, and signs that are no
    /// tags stay.
    #[test]
    fn text_of_a_box() {
        let text = |text : &str| saying(text, None, true).map(|one| (one.thought, one.text));
        assert_eq!(text("<C8>Sie ist Kranken-<BR>schwester.<PR>Im Ex-<BR>Hotel <C7>hier<C2>."), Some((true, "Sie ist Krankenschwester. Im Ex-Hotel hier.".into())));
        assert_eq!(text("<C2>Ja -<BR>nein<SP03> <3 <x>"), Some((false, "Ja - nein <3 <x>".into())));
        assert_eq!(text("<C2> <BR>"), None);
        assert_eq!(saying("A well-<BR>known man.", None, false).unwrap().text, "A well-known man.");
    }
}
