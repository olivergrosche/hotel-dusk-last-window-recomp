//! Shows a text at once instead of letter by letter, if the player wants that.
//!
//! Both games can do it themselves, but only use it for a few texts. So everything
//! that a text does on its way, like another color, still happens.

use crate::{Cpu, Memory};

/// Hotel Dusk goes through the letters in a loop, usually one for each picture. How
/// often it does so is here on the stack (0x02044408). The loop also ends with the
/// text, and no text is longer than this many turns, with all its pauses.
const TURNS : u32 = 8;
const ENOUGH : u32 = 4096;

/// Hotel Dusk is about to show the next letters of a box (0x0204446c).
#[unsafe(no_mangle)]
unsafe extern "C" fn letters_counted(cpu : *const Cpu, mem : *mut Memory) {
    let (cpu, mem) = unsafe { (&*cpu, &mut *mem) };
    if mem.video.input.instant {
        mem.write32(cpu.r[13] + TURNS, ENOUGH);
    }
}

/// Last Window looks whether a text has the member `no_wait` (0x02046f9c): R0. Then
/// it shows all letters at once.
#[unsafe(no_mangle)]
unsafe extern "C" fn wait_checked(cpu : *mut Cpu, mem : *mut Memory) {
    let (cpu, mem) = unsafe { (&mut *cpu, &mut *mem) };
    if mem.video.input.instant {
        cpu.r[0] = 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without the setting both games stay as they are.
    #[test]
    fn only_if_wanted() {
        let (mut cpu, mut mem) = (Cpu::default(), Memory::default());
        cpu.r[13] = 0x0200_1000;
        mem.write32(cpu.r[13] + TURNS, 1);
        for (instant, turns, no_wait) in [(false, 1, 0), (true, ENOUGH, 1)] {
            mem.video.input.instant = instant;
            cpu.r[0] = 0;
            unsafe {
                letters_counted(&cpu, &mut mem);
                wait_checked(&mut cpu, &mut mem);
            }
            assert_eq!((mem.read32(cpu.r[13] + TURNS), cpu.r[0]), (turns, no_wait));
        }
    }
}
