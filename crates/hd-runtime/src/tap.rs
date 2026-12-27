//! Lets the player tap anywhere to go on with a text.
//!
//! When a box is full, the game shows a small arrow in a corner and waits for a
//! button, or for the pen on the arrow. Here every new touch counts as one on
//! the arrow, also one on the other page or beside the book.

use crate::video::Input;
use crate::{Cpu, Memory};

/// The pen, as the game keeps it. This byte is only set in the picture in which
/// the pen comes down (0x020098f0).
const PEN_CAME : u32 = 0x0210_0D3A + 0x11;

/// The box has the address of a number here if Kyle can interrupt (0x020453d0).
/// Then there is a second place to touch, and the number is `CAN_INTERRUPT`
/// until it was touched.
const INTERRUPTION : u32 = 0x2F0;
const CAN_INTERRUPT : u16 = -1i16 as u16;

/// A touch beside the touch screen is remembered for so many pictures. The game
/// may need more than one for its work.
const REMEMBERED : u32 = 3;

#[derive(Default)]
pub struct Tap {
    is_down : bool,
    /// The picture in which a touch began that was not used yet.
    began : Option<u32>,
    /// The text went on because of this touch, so it must not do anything else:
    /// an answer may appear under it.
    is_used : bool,
}

impl Tap {
    /// Once for each picture. Returns what the game gets to see of the input.
    pub fn note(&mut self, input : Input, frame : u32) -> Input {
        if input.touched && !self.is_down {
            self.began = Some(frame);
        }
        self.is_down = input.touched;
        self.is_used &= input.touched;
        Input { pen : input.pen.filter(|_| !self.is_used), ..input }
    }

    /// Whether there is a new touch that the game does not see.
    fn is_beside(&self, input : &Input, frame : u32) -> bool {
        input.pen.is_none() && self.began.is_some_and(|began| frame.wrapping_sub(began) <= REMEMBERED)
    }
}

/// A box waits, and the game looked whether the pen came down on the arrow: R0.
/// R7 is the box.
#[unsafe(no_mangle)]
unsafe extern "C" fn arrow_checked(cpu : *mut Cpu, mem : *mut Memory) {
    let (cpu, mem) = unsafe { (&mut *cpu, &mut *mem) };
    let interruption = mem.read32(cpu.r[7] + INTERRUPTION);
    // Whoever misses the place for that would lose the question for good
    if interruption != 0 && mem.read16(interruption) == CAN_INTERRUPT {
        return;
    }
    if mem.read8(PEN_CAME) != 0 || mem.tap.is_beside(&mem.video.input, mem.io.frame) {
        cpu.r[0] = 1;
        mem.tap.began = None;
        mem.tap.is_used = mem.tap.is_down;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOX : u32 = 0x0200_1000;
    const NUMBER : u32 = 0x0200_2000;

    /// The next picture. The game sees the pen coming down in the same one.
    fn picture(mem : &mut Memory, touched : bool, pen : Option<(u8, u8)>) {
        let had_pen = mem.video.input.pen.is_some();
        mem.io.frame += 1;
        mem.video.input = mem.tap.note(Input { pen, touched, ..Input::default() }, mem.io.frame);
        let came = mem.video.input.pen.is_some() && !had_pen;
        mem.write8(PEN_CAME, came as u8);
    }

    /// Whether the text goes on. The pen is never on the arrow.
    fn goes_on(mem : &mut Memory) -> bool {
        let mut cpu = Cpu::default();
        cpu.r[7] = BOX;
        unsafe { arrow_checked(&mut cpu, mem) };
        cpu.r[0] == 1
    }

    /// Every touch goes on once, wherever it is. While it lasts, the game sees
    /// no pen that could choose something else.
    #[test]
    fn once_for_each_touch() {
        for pen in [Some((5, 6)), None] {
            let mut mem = Memory::default();
            for _ in 0..2 {
                picture(&mut mem, true, pen);
                assert!(goes_on(&mut mem));
                picture(&mut mem, true, pen);
                assert!(!goes_on(&mut mem));
                assert_eq!(mem.video.input.pen, None);
                picture(&mut mem, false, None);
                assert!(!goes_on(&mut mem));
            }
            picture(&mut mem, true, Some((5, 6)));
            assert_eq!(mem.video.input.pen, Some((5, 6)));
        }
    }

    /// A touch from before the box waited does not count.
    #[test]
    fn old_touch() {
        let mut mem = Memory::default();
        (0..=REMEMBERED + 1).for_each(|_| picture(&mut mem, true, None));
        assert!(!goes_on(&mut mem));
    }

    /// While Kyle can interrupt, only the two places of the game count.
    #[test]
    fn interruption() {
        let mut mem = Memory::default();
        mem.write32(BOX + INTERRUPTION, NUMBER);
        mem.write16(NUMBER, CAN_INTERRUPT);
        picture(&mut mem, true, Some((5, 6)));
        assert!(!goes_on(&mut mem));
        mem.write16(NUMBER, 0);
        assert!(goes_on(&mut mem));
    }
}
