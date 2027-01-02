//! Walks the way Kyle looks: forward, back, and turning on the spot. The games only
//! walk to where the pen or the D-pad points on the map, which feels wrong on the page
//! that shows what he sees.

use crate::video::Input;
use crate::{Cpu, Memory, Title};

/// What the finger on the left page does: to the right and forward, each from -1 to 1.
pub type Stick = [f32; 2];

/// So much of each way does nothing, so that a finger can go straight up.
const REST : f32 = 0.3;

/// The fastest turn, in degrees for a picture.
const TURN : f32 = 2.0;

/// One way of the stick without its rest.
fn beyond_rest(part : f32) -> f32 {
    ((part.abs() - REST) / (1.0 - REST)).clamp(0.0, 1.0).copysign(part)
}

/// How far he turns in a picture, in degrees to the right. Slow at first, to aim.
fn turn([right, _] : Stick) -> f32 {
    let part = beyond_rest(right);
    part * part.abs().sqrt() * TURN
}

/// How fast he walks forward, from -1 to 1.
fn pace([_, forward] : Stick) -> f32 {
    beyond_rest(forward)
}

/// The stick, if the pen is not down: it walks, too.
fn stick(input : &Input) -> Option<Stick> {
    input.stick.filter(|_| input.pen.is_none())
}

// Hotel Dusk walks in the function at 0x0202d97c. What follows are places in the object
// at R10.

/// The angle of his eyes, a number with a fraction. Pi is up on the map, and it grows to
/// the left.
const ANGLE : u32 = 0x184;
const MAP : u32 = 0x1_5538;
/// Whether the pen or the D-pad wants him to walk.
const WALKS : u32 = 0x1_553C;
/// Where to, on the page.
const GOAL : u32 = 0x1_5540;
/// In the map: where on the page he is.
const PLACE : u32 = 0x87C;

/// How far away the goal is, in pixels. He runs when it is further than 64.
const NEAR : f32 = 35.0;
const FAR : f32 = 70.0;
/// He runs when the stick is this far.
const RUNS : f32 = 0.7;

fn fraction(mem : &mut Memory, addr : u32) -> f32 {
    f32::from_bits(mem.read32(addr))
}

/// It is known where he shall walk (0x0202ddf8). If R5 is 1 he walks away from there
/// and does not turn round.
#[unsafe(no_mangle)]
unsafe extern "C" fn goal_known(cpu : *mut Cpu, mem : *mut Memory) {
    let (cpu, mem) = unsafe { (&mut *cpu, &mut *mem) };
    let object = cpu.r[10];
    let Some(pace) = stick(&mem.video.input).map(pace).filter(|pace| *pace != 0.0) else { return };
    if mem.read32(object + WALKS) != 0 {
        return;
    }
    let map = mem.read32(object + MAP);
    let (across, down) = fraction(mem, object + ANGLE).sin_cos();
    let far = if pace > RUNS { FAR } else { NEAR };
    for (n, part) in [across, down].into_iter().enumerate() {
        let n = n as u32 * 4;
        let place = mem.read32(map + PLACE + n) as i32;
        mem.write32(object + GOAL + n, (place + (part * far).round() as i32) as u32);
    }
    mem.write32(object + WALKS, 1);
    cpu.r[5] = (pace < 0.0) as u32;
}

/// He is about to get his new angle, which is in R4 (0x0202e320).
#[unsafe(no_mangle)]
unsafe extern "C" fn angle_known(cpu : *mut Cpu, mem : *mut Memory) {
    use std::f32::consts::TAU;
    let (cpu, mem) = unsafe { (&mut *cpu, &mut *mem) };
    let Some(turn) = stick(&mem.video.input).map(turn).filter(|turn| *turn != 0.0) else { return };
    // Not from R4, which the game pulls towards the walls
    let angle = fraction(mem, cpu.r[10] + ANGLE) - turn.to_radians();
    cpu.r[4] = angle.rem_euclid(TAU).to_bits();
}

// Last Window walks in the function `Walk::main` of its scripts, once every two
// pictures. What follows are the numbers of its variables.

/// His angle in degrees. 0 is up, and it grows to the right.
const LOOKS : u32 = 19;
/// Where he turned to last: 5 is right and -5 left.
const TURNED : u32 = 61;
const PICTURES : f32 = 2.0;

/// The button up. With one of the D-pad the script walks; the direction is changed below.
const UP : u16 = 1 << 4;

/// The script looks for doors in each of its steps. So long ago that may be.
const RECENT : u32 = 6;

#[derive(Default)]
pub struct Walk {
    /// When the script walked last.
    seen : Option<u32>,
    /// The part of a degree that he has not turned yet.
    rest : f32,
}

/// What the game gets of the input. Without the script that walks, up would do
/// something else.
pub fn press(mem : &mut Memory, input : Input) -> Input {
    let is_recent = mem.walk.seen.is_some_and(|seen| mem.io.frame.wrapping_sub(seen) <= RECENT);
    let moves = stick(&input).is_some_and(|stick| turn(stick) != 0.0 || pace(stick) != 0.0);
    if mem.title == Title::LastWindow && is_recent && moves {
        return Input { buttons : input.buttons | UP, ..input };
    }
    mem.walk.rest = 0.0;
    input
}

/// A script of Last Window calls a function with so many arguments. R4 is where its
/// variables are and R6 the end of the arguments, each with its kind first.
pub fn script_calls(cpu : &Cpu, mem : &mut Memory, count : u16, is_called : impl Fn(&mut Memory, &str) -> bool) {
    if count == 5 && is_called(mem, "checkPointEvent") {
        mem.walk.seen = Some(mem.io.frame);
    }
    let Some(stick) = stick(&mem.video.input) else { return };
    let argument = |back : u32| cpu.r[6] - back * 8 + 4;
    match count {
        // The direction of the D-pad. He turns here, and then is asked to walk that way
        2 if is_called(mem, "atan") => {
            let angle = cpu.r[4] + LOOKS * 8 + 4;
            let all = mem.walk.rest + turn(stick) * PICTURES;
            let turned = all.trunc();
            mem.walk.rest = all - turned;
            let looks = (mem.read32(angle) as i32 + turned as i32).rem_euclid(360);
            mem.write32(angle, looks as u32);
            if turned != 0.0 {
                mem.write32(cpu.r[4] + TURNED * 8 + 4, if turned > 0.0 { 5 } else { -5i32 as u32 });
            }
            let (across, up) = (looks as f32).to_radians().sin_cos();
            for (back, part) in [(2, across), (1, up)] {
                mem.write32(argument(back), (part * 1000.0).round() as i32 as u32);
            }
        }
        // How far he walks in this step
        4 if is_called(mem, "checkLineCollision") => {
            let pace = pace(stick);
            // Back he only walks at half the speed
            let part = if pace < 0.0 { pace / 2.0 } else if pace > 0.0 { 0.4 + pace * 0.6 } else { 0.0 };
            for back in [2, 1] {
                let way = mem.read32(argument(back)) as i32;
                mem.write32(argument(back), (way as f32 * part) as i32 as u32);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::{FRAC_PI_2, PI};

    const OBJECT : u32 = 0x0200_1000;
    const MAP_OF_IT : u32 = 0x0203_0000;
    const VARIABLES : u32 = 0x0204_0000;
    const STACK : u32 = 0x0204_1000;

    fn push(stick : Option<Stick>) -> Input {
        Input { stick, ..Input::default() }
    }

    /// A little does nothing, and the whole way is the fastest.
    #[test]
    fn stick_has_a_rest() {
        assert_eq!((turn([0.3, 1.0]), turn([1.0, 0.0]), turn([-1.0, 0.0])), (0.0, TURN, -TURN));
        assert_eq!((pace([1.0, 0.2]), pace([0.0, 1.0]), pace([0.0, -1.0])), (0.0, 1.0, -1.0));
        let pen = Input { pen : Some((1, 1)), ..push(Some([1.0, 1.0])) };
        assert_eq!(stick(&pen), None);
    }

    /// Kyle looks at `angle` in the middle of the page. Returns the goal, whether he
    /// walks, whether backwards, and his new angle.
    fn hotel_dusk(angle : f32, input : Input, walks : u32) -> ([i32; 2], u32, u32, f32) {
        let (mut cpu, mut mem) = (Cpu::default(), Memory::default());
        cpu.r[10] = OBJECT;
        cpu.r[4] = angle.to_bits();
        for (addr, value) in [(OBJECT + ANGLE, angle.to_bits()), (OBJECT + MAP, MAP_OF_IT), (OBJECT + WALKS, walks), (MAP_OF_IT + PLACE, 96), (MAP_OF_IT + PLACE + 4, 128)] {
            mem.write32(addr, value);
        }
        mem.video.input = input;
        unsafe {
            goal_known(&mut cpu, &mut mem);
            angle_known(&mut cpu, &mut mem);
        }
        ([0, 4].map(|n| mem.read32(OBJECT + GOAL + n) as i32), mem.read32(OBJECT + WALKS), cpu.r[5], f32::from_bits(cpu.r[4]))
    }

    /// Forward is where he looks, and back the same without turning round.
    #[test]
    fn hotel_dusk_walks_where_he_looks() {
        // Up on the map, to the right, and slowly
        assert_eq!(hotel_dusk(PI, push(Some([0.0, 1.0])), 0), ([96, 58], 1, 0, PI));
        assert_eq!(hotel_dusk(FRAC_PI_2, push(Some([0.0, 1.0])), 0), ([166, 128], 1, 0, FRAC_PI_2));
        assert_eq!(hotel_dusk(PI, push(Some([0.0, 0.6])), 0).0, [96, 93]);
        assert_eq!(hotel_dusk(PI, push(Some([0.0, -1.0])), 0), ([96, 93], 1, 1, PI));
        // The D-pad goes before, and without a stick nothing changes
        assert_eq!(hotel_dusk(PI, push(Some([0.0, 1.0])), 1).0, [0, 0]);
        assert_eq!(hotel_dusk(PI, push(None), 0), ([0, 0], 0, 0, PI));
    }

    /// He turns on the spot, to the right from up to the right side of the map.
    #[test]
    fn hotel_dusk_turns() {
        let (_, walks, _, angle) = hotel_dusk(PI, push(Some([1.0, 0.0])), 0);
        assert_eq!(walks, 0);
        assert!((PI - angle - TURN.to_radians()).abs() < 1e-5, "{angle}");
        let angle = hotel_dusk(0.01, push(Some([1.0, 0.0])), 0).3;
        assert!(angle > 6.0 && angle < 6.3, "{angle}");
    }

    /// One step of the script: the direction, his angle and how far he walks.
    fn last_window(mem : &mut Memory, looks : i32) -> ([i32; 2], i32, [i32; 2]) {
        let mut cpu = Cpu::default();
        (cpu.r[4], cpu.r[6]) = (VARIABLES, STACK);
        mem.write32(VARIABLES + LOOKS * 8 + 4, looks as u32);
        let mut call = |count : u16, name : &str, arguments : [i32; 2]| {
            [(12, arguments[0]), (4, arguments[1])].into_iter().for_each(|(back, value)| mem.write32(STACK - back, value as u32));
            script_calls(&cpu, mem, count, |_, text| text == name);
            [12, 4].map(|back| mem.read32(STACK - back) as i32)
        };
        call(5, "checkPointEvent", [0, 0]);
        let direction = call(2, "atan", [0, 25]);
        let way = call(4, "checkLineCollision", [100, -200]);
        (direction, mem.read32(VARIABLES + LOOKS * 8 + 4) as i32, way)
    }

    #[test]
    fn last_window_walks_where_he_looks() {
        let mut mem = Memory::default();
        mem.title = Title::LastWindow;
        // Nobody touches the page
        assert_eq!(last_window(&mut mem, 90), ([0, 25], 90, [100, -200]));
        mem.video.input = push(Some([0.0, 1.0]));
        assert_eq!(last_window(&mut mem, 90), ([1000, 0], 90, [100, -200]));
        mem.video.input = push(Some([0.0, -1.0]));
        assert_eq!(last_window(&mut mem, 180), ([0, -1000], 180, [-50, 100]));
        // On the spot, also over the top
        mem.video.input = push(Some([-1.0, 0.0]));
        assert_eq!(last_window(&mut mem, 1).1, 357);
        assert_eq!(last_window(&mut mem, 1).2, [0, 0]);
        // Parts of a degree are not lost
        mem.video.input = push(Some([0.4, 0.0]));
        let mut looks = 0;
        (0..50).for_each(|_| looks = last_window(&mut mem, looks).1);
        assert!((8..=13).contains(&looks), "{looks}");
    }

    /// The button is only pressed while the script walks.
    #[test]
    fn up_only_while_walking() {
        let mut mem = Memory::default();
        mem.title = Title::LastWindow;
        let input = push(Some([0.0, 1.0]));
        assert_eq!(press(&mut mem, input).buttons, 0);
        last_window(&mut mem, 0);
        assert_eq!(press(&mut mem, input).buttons, UP);
        assert_eq!(press(&mut mem, push(Some([0.1, 0.1]))).buttons, 0);
        mem.io.frame += RECENT + 1;
        assert_eq!(press(&mut mem, input).buttons, 0);
        last_window(&mut mem, 0);
        mem.title = Title::HotelDusk;
        assert_eq!(press(&mut mem, input).buttons, 0);
    }
}
