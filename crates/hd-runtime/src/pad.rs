//! The gamepad.

#[cfg_attr(target_os = "android", path = "pad/phone.rs")]
#[cfg_attr(not(target_os = "android"), path = "pad/pc.rs")]
pub mod source;

use crate::controls::PADS;
pub use source::Button;
use source::Pads;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// How far the stick has to be moved. Two directions at once are possible.
const FAR : f32 = 0.5;

/// A resting stick is never exactly in the middle.
const REST : f32 = 0.15;

/// How often the pen moves.
const TICK : Duration = Duration::from_millis(8);

/// The player wants the gamepad to rumble.
pub static RUMBLES : AtomicBool = AtomicBool::new(false);

/// So long a gamepad answers to one kick of the Rumble Pak, whose own motor only jerks.
/// The next kick begins again, so that many make one long rumble.
pub const KICK : Duration = Duration::from_millis(100);

/// The weakest kick that can be felt.
const WEAKEST : f32 = 0.25;

/// The Rumble Pak of the game has kicked.
pub fn kick(strength : f32) {
    /// The kick that is still felt, and how strong it is.
    static LAST : Mutex<Option<(Instant, f32)>> = Mutex::new(None);
    if !RUMBLES.load(Relaxed) {
        return;
    }
    let mut last = LAST.lock().unwrap();
    // A weak one must not end a strong one
    if last.is_none_or(|(time, old)| time.elapsed() > KICK || strength >= old) {
        *last = Some((Instant::now(), strength));
        source::kick(strength.max(WEAKEST));
    }
}

/// What the player does with it.
pub struct State {
    /// The buttons that are held.
    pub held : Vec<Button>,
    /// How far the right stick moved the pen since the last time, to the right
    /// and down. Held as far as possible it is 1 in a second.
    pub motion : [f32; 2],
}

/// Calls `tell` whenever the player does something, in a thread of its own,
/// until it returns false. A PC where this does not work can still be played
/// with the mouse and the keyboard.
pub fn watch(tell : impl Fn(State) -> bool + Send + 'static) {
    std::thread::spawn(move || {
        let mut pads = match Pads::open() {
            Ok(pads) => pads,
            Err(error) => return eprintln!("{error}"),
        };
        let (mut old, mut speed, mut last) = (Vec::new(), [0.0; 2], Instant::now());
        loop {
            // While the stick is held nothing new happens, but the pen moves
            let moves = speed != [0.0; 2];
            if !pads.wait(moves.then_some(TICK)) && !moves {
                return;
            }
            let sticks = pads.sticks();
            // The left stick does the same as the four buttons for the directions
            let held = held(|button| pads.is_pressed(button) || sticks.iter().any(|[left, _]| points_to(button, *left)));
            let time = last.elapsed();
            if held == old && moves && time < TICK {
                continue; // the stick sends events faster than anybody can see
            }
            let motion = speed.map(|speed| speed * time.as_secs_f32());
            if (held != old || moves) && !tell(State { held : held.clone(), motion }) {
                return;
            }
            speed = sticks.iter().map(|[_, right]| pen_speed(*right)).find(|speed| *speed != [0.0; 2]).unwrap_or_default();
            (old, last) = (held, Instant::now());
        }
    });
}

/// Slow near the middle, so that small things can be hit. Up is positive for
/// the stick, but down for the pen.
fn pen_speed([x, y] : [f32; 2]) -> [f32; 2] {
    let far = x.hypot(y);
    if far < REST { [0.0; 2] } else { [x * far, -y * far] }
}

fn held(is_held : impl Fn(Button) -> bool) -> Vec<Button> {
    PADS.iter().map(|(button, _)| *button).filter(|button| is_held(*button)).collect()
}

/// Up and right are positive.
fn points_to(button : Button, [x, y] : [f32; 2]) -> bool {
    match button {
        Button::DPadUp => y > FAR,
        Button::DPadDown => y < -FAR,
        Button::DPadLeft => x < -FAR,
        Button::DPadRight => x > FAR,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A resting stick is never exactly in the middle.
    #[test]
    fn stick() {
        let buttons = |stick| held(|button| points_to(button, stick));
        assert_eq!(buttons([0.2, -0.3]), []);
        assert_eq!(buttons([0.0, 1.0]), [Button::DPadUp]);
        assert_eq!(buttons([-0.7, -0.7]), [Button::DPadDown, Button::DPadLeft]);
    }

    /// The pen stands still, creeps or runs, and goes up when the stick does.
    #[test]
    fn pen() {
        assert_eq!(pen_speed([0.1, -0.1]), [0.0, 0.0]);
        assert_eq!(pen_speed([0.5, 0.0]), [0.25, 0.0]);
        assert_eq!(pen_speed([0.0, 1.0]), [0.0, -1.0]);
    }
}
