//! The touch panel and the buttons that only the ARM7 can read.

use super::{LAST, Parts, Reply, result};
use crate::Memory;
use crate::settings::STEPS_PER_PIXEL;

pub const CHANNEL : u32 = 6;

/// The buttons X and Y, in the bits after those of KEYINPUT (0x02009510).
const BUTTONS : u32 = 0x027F_FFA8;
/// All up: X, Y and a debug button.
const RELEASED : u16 = 0x2C00;
/// The game (0x02004dec) goes to sleep when it sees this.
const LID_CLOSED : u16 = 1 << 15;
const X_AND_Y : u16 = 0x0C00;

/// The last measurement: position (12 bits each), whether the panel is
/// touched, then what is wrong with the position (2 bits). Seen in the
/// function at 0x020cae70.
const SAMPLE : u32 = 0x027F_FFAA;
const TOUCHED : u32 = 1 << 24;
/// Without the pen both coordinates are wrong, as the program of the ARM7 says
/// at 0x0238d348. Only this tells the game (0x02009784) that the pen was
/// lifted; before that it does not see a new touch.
const NO_POSITION : u32 = 3 << 25;

/// Measure once, the only request of Hotel Dusk (0x020cab4c).
const MEASURE : u16 = 0;
/// Last Window lets the ARM7 measure all the time: so many times in a picture,
/// the first time in the line of the second word. Its answers were read from the
/// function at 0x02076f34.
const START : u16 = 1;
const STOP : u16 = 2;
/// Not an answer: there is a new measurement.
const MEASURED : u16 = 0x10;

const DONE : u32 = 0;
/// GBATEK, "DS Video Stuff": the lines of a picture, with those that are not seen.
const LINES : u32 = 263;

#[derive(Default)]
pub struct Touch {
    parts : Parts,
    /// How often it measures in a picture, and the first line for it.
    repeats : Option<(u32, u32)>,
}

/// Shows the game which of its buttons are pressed and whether it is closed.
pub fn show_buttons(mem : &mut Memory) {
    let input = mem.video.input;
    let lid = if input.lid_closed { LID_CLOSED } else { 0 };
    mem.write16(BUTTONS, RELEASED & !(input.buttons & X_AND_Y) | lid);
}

pub(super) fn answer(mem : &mut Memory, data : u32) -> Reply {
    let touch = &mut mem.arm7.touch;
    let Some(words) = touch.parts.receive(data) else { return Reply::Nothing };
    let (command, count) = (words[0] >> 8, words[0] as u32 & 0xFF);
    match command {
        MEASURE => measure(mem),
        START if (1..=4).contains(&count) => touch.repeats = Some((count, words[1] as u32)),
        STOP => touch.repeats = None,
        _ => return Reply::Unknown,
    }
    result(command, DONE)
}

/// Measures in some screen lines, if the game wants that. Tells it so then.
pub(super) fn next_line(mem : &mut Memory, line : u32) -> Option<u32> {
    let (count, first) = mem.arm7.touch.repeats?;
    (0..count).any(|n| (first + n * LINES / count) % LINES == line).then(|| {
        measure(mem);
        LAST | (MEASURED as u32) << 8
    })
}

/// Leaves the place of the pen where the game looks for it.
fn measure(mem : &mut Memory) {
    let sample = mem.video.input.pen.map_or(NO_POSITION, |(x, y)| {
        let steps = |pixel : u8| pixel as u32 * STEPS_PER_PIXEL as u32;
        TOUCHED | steps(y) << 12 | steps(x)
    });
    mem.write16(SAMPLE, sample as u16);
    mem.write16(SAMPLE + 2, (sample >> 16) as u16);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A measurement replaces the old one, with or without the pen; other
    /// requests have no answer.
    #[test]
    fn measures_the_pen() {
        let mut mem = Memory::default();
        mem.write16(SAMPLE + 2, 0xFFFF);
        assert_eq!(answer(&mut mem, 0x0300_0100), Reply::Unknown);
        assert_eq!(mem.read16(SAMPLE + 2), 0xFFFF);
        assert_eq!(answer(&mut mem, 0x0300_0000), Reply::Send(0x0100_0000));
        assert_eq!((mem.read16(SAMPLE), mem.read16(SAMPLE + 2)), (0, 0x0600));
        mem.video.input.pen = Some((0x12, 0x34));
        answer(&mut mem, 0x0300_0000);
        assert_eq!((mem.read16(SAMPLE), mem.read16(SAMPLE + 2)), (0x0120, 0x0134));
    }

    /// Last Window: measures four times in a picture until it is told to stop.
    #[test]
    fn measures_all_the_time() {
        let mut mem = Memory::default();
        let lines = |mem : &mut Memory| (0..LINES).filter(|line| next_line(mem, *line).is_some()).collect::<Vec<_>>();
        assert_eq!(answer(&mut mem, 0x0200_0104), Reply::Nothing);
        assert_eq!(answer(&mut mem, 0x0101_0000), Reply::Send(LAST | 0x100));
        mem.video.input.pen = Some((10, 20));
        assert_eq!(lines(&mut mem), [0, 65, 131, 197]);
        assert_eq!(mem.read16(SAMPLE) as u32 | (mem.read16(SAMPLE + 2) as u32) << 16, TOUCHED | 320 << 12 | 160);
        assert_eq!(answer(&mut mem, 0x0300_0200), Reply::Send(LAST | 0x200));
        assert!(lines(&mut mem).is_empty());
    }
}
