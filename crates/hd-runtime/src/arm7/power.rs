//! The power of the console: the sleep while it is closed, the lights of the
//! screens and the amplifiers.
//!
//! The requests were read from the functions of the game at 0x020cb764-0x020cc394
//! and from their other side in the program of the ARM7 (0x0238d900-0x0238e1b0).
//!
//! Last Window has a newer library with other numbers, see `newer`. There the
//! functions are at 0x02077cec-0x02078464, and their other side at 0xcafc-0xd384 in
//! the program of the ARM7.

use super::{Parts, Reply, result};
use crate::Memory;
use hd_rom::Title;

pub const CHANNEL : u32 = 8;

// Commands
const PREPARE_SLEEP : u16 = 0x60;
const SLEEP : u16 = 0x61;
const SWITCH : u16 = 0x63;
const WRITE : u16 = 0x64;
const READ : u16 = 0x65;
/// Added to the number of the register in the answer to `READ`.
const VALUE : u32 = 0x70;

/// The commands of the newer library: `CONTROL` is for everything but the sleep, by
/// a number, and `WOKE` is what the ARM7 says at the end of the sleep.
const CONTROL : u16 = 0x61;
const NEWER_SLEEP : u16 = 0x62;
const WOKE : u32 = 0x63;

const DONE : u32 = 0;
/// One of the reasons to wake up.
const LID_OPENS : u16 = 1 << 2;
/// The lights that were on before, in the order of `LIGHTS`.
const WERE_LIT : [u16; 2] = [1 << 5, 1 << 6];

/// The lights in register 0, first that of the upper screen. GBATEK, "DS Power
/// Management Device".
const LIGHTS : [u8; 2] = [1 << 3, 1 << 2];
const SOUND : u8 = 1 << 0;

pub struct Power {
    parts : Parts,
    registers : [u8; 4],
    /// The lights to switch on again at the end of the sleep.
    asleep : Option<u8>,
}

impl Default for Power {
    fn default() -> Power {
        Power { parts : Parts::default(), registers : [SOUND | LIGHTS[0] | LIGHTS[1], 0, 0, 0], asleep : None }
    }
}

impl Power {
    /// Whether the light of a screen is on.
    pub fn is_lit(&self, screen : usize) -> bool {
        self.registers[0] & LIGHTS[screen] != 0
    }

    pub fn is_asleep(&self) -> bool {
        self.asleep.is_some()
    }

    /// Ends the sleep when the lid is open, and has a message for the game then.
    pub(super) fn wake(&mut self, lid_closed : bool, title : Title) -> Option<u32> {
        let wakes = self.asleep.take_if(|_| !lid_closed);
        self.registers[0] |= wakes.unwrap_or(0);
        // The older ARM7 sends an empty message (0x0238e168)
        wakes.map(|_| if title == Title::LastWindow { WOKE << 8 } else { 0 })
    }

    /// Switches parts of register 0, by the numbers in the table at 0x0238debc.
    fn switch(&mut self, number : u16) -> bool {
        let (bits, on) = match number {
            1..=3 => return true, // the light next to the hinge
            4 | 5 => (LIGHTS[1], number == 4),
            6 | 7 => (LIGHTS[0], number == 6),
            8 | 9 => (LIGHTS[0] | LIGHTS[1], number == 8),
            10 | 11 => (SOUND, number == 10),
            _ => return false,
        };
        self.registers[0] = if on { self.registers[0] | bits } else { self.registers[0] & !bits };
        true
    }
}

pub(super) fn answer(mem : &mut Memory, data : u32) -> Reply {
    let power = &mut mem.arm7.power;
    let Some(words) = power.parts.receive(data) else { return Reply::Nothing };
    let (command, first, second) = (words[0] >> 8, words[0] & 0xFF, words[1]);
    match mem.title {
        Title::HotelDusk => older(power, command, first, second),
        Title::LastWindow => newer(power, command, first, second),
    }
}

/// The library of Last Window. `CONTROL` also switches the amplifier of the
/// microphone (register 2) and sets how strong it is (register 3).
fn newer(power : &mut Power, command : u16, first : u16, second : u16) -> Reply {
    match command {
        PREPARE_SLEEP => result(command, DONE),
        NEWER_SLEEP if first & LID_OPENS != 0 => {
            // One bit higher than in the older library
            let lights = LIGHTS.into_iter().zip(WERE_LIT).filter(|(_, was_lit)| first & was_lit << 1 != 0);
            power.asleep = Some(lights.map(|(light, _)| light).sum());
            result(command, DONE)
        }
        CONTROL => {
            let registers = &mut power.registers;
            let mut value = DONE;
            match first {
                1..=11 => _ = power.switch(first),
                12..=14 => {} // the sound is mute, and the console goes off
                15 => {
                    value = match second {
                        0 => registers[1] & 1, // the battery is low
                        1 => registers[0] & (LIGHTS[0] | LIGHTS[1]),
                        2 => registers[0] & SOUND,
                        4 => registers[2] & 1,
                        5 => registers[3] & 3,
                        _ => 0,
                    } as u32
                }
                16 => registers[2] = second as u8 & 1,
                17 => registers[3] = second as u8 & 3,
                18 => {} // the light next to the hinge
                19 if second < 4 => value = registers[second as usize] as u32,
                20 if second >> 8 < 4 => registers[second as usize >> 8] = second as u8,
                _ => return Reply::Unknown,
            }
            result(command, value)
        }
        _ => Reply::Unknown,
    }
}

fn older(power : &mut Power, command : u16, first : u16, second : u16) -> Reply {
    match command {
        PREPARE_SLEEP => result(command, DONE),
        SLEEP if first & LID_OPENS != 0 => {
            let lights = LIGHTS.into_iter().zip(WERE_LIT).filter(|(_, was_lit)| first & was_lit != 0);
            power.asleep = Some(lights.map(|(light, _)| light).sum());
            Reply::Nothing
        }
        SWITCH if power.switch(second) => result(command, DONE),
        WRITE if first < 4 => {
            power.registers[first as usize] = second as u8;
            result(command, DONE)
        }
        READ if first < 4 => {
            let value = power.registers[first as usize] as u32;
            Reply::Send(super::LAST | (VALUE + first as u32) << 8 | value)
        }
        _ => Reply::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Last Window switches the amplifier of the microphone on, asks which lights are
    /// on, and sleeps until the lid is open.
    #[test]
    fn newer_library() {
        let mut mem = Memory::default();
        mem.title = Title::LastWindow;
        let mut send = |first : u32, second : u32| {
            assert_eq!(answer(&mut mem, 0x0200_0000 | first), Reply::Nothing);
            answer(&mut mem, 0x0101_0000 | second)
        };
        assert_eq!(send(0x6110, 1), Reply::Send(0x0100_6100));
        assert_eq!(send(0x610F, 4), Reply::Send(0x0100_6101));
        assert_eq!(send(0x6109, 0), Reply::Send(0x0100_6100));
        assert_eq!(send(0x610F, 1), Reply::Send(0x0100_6100));
        assert_eq!(send(0x6244, 0), Reply::Send(0x0100_6200));
        assert_eq!((mem.arm7.power.wake(true, mem.title), mem.arm7.power.is_asleep()), (None, true));
        assert_eq!((mem.arm7.power.wake(false, mem.title), mem.arm7.power.is_asleep()), (Some(0x6300), false));
        assert_eq!([0, 1].map(|screen| mem.arm7.power.is_lit(screen)), [true, false]);
    }

    /// The game sleeps from its request until the lid is open again. Then the
    /// light it asked for goes on.
    #[test]
    fn sleeps_while_closed() {
        let mut mem = Memory::default();
        assert_eq!(answer(&mut mem, 0x0300_6000), Reply::Send(0x0100_6000));
        mem.arm7.power.registers[0] = 0;
        assert_eq!(answer(&mut mem, 0x0200_612C), Reply::Nothing);
        assert!(!mem.arm7.power.is_asleep());
        assert_eq!(answer(&mut mem, 0x0101_0000), Reply::Nothing);
        assert_eq!((mem.arm7.power.wake(true, mem.title), mem.arm7.power.is_asleep()), (None, true));
        assert_eq!((mem.arm7.power.wake(false, mem.title), mem.arm7.power.is_asleep()), (Some(0), false));
        assert_eq!(mem.arm7.power.wake(false, mem.title), None);
        assert_eq!([0, 1].map(|screen| mem.arm7.power.is_lit(screen)), [true, false]);
    }

    /// Both lights go off and on, as the game asks for it when it sleeps, and
    /// it can read that back.
    #[test]
    fn switches_the_lights() {
        let mut mem = Memory::default();
        let mut switch = |number : u32| {
            answer(&mut mem, 0x0200_6300);
            assert_eq!(answer(&mut mem, 0x0101_0000 | number), Reply::Send(0x0100_6300));
            ([0, 1].map(|screen| mem.arm7.power.is_lit(screen)), answer(&mut mem, 0x0300_6500))
        };
        assert_eq!(switch(9), ([false, false], Reply::Send(0x0100_7001)));
        assert_eq!(switch(6), ([true, false], Reply::Send(0x0100_7009)));
        assert_eq!(switch(4), ([true, true], Reply::Send(0x0100_700D)));
    }
}
