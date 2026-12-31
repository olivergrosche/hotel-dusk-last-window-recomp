//! The gamepads of an Android device: Java sees them and calls `change`.

use std::sync::{Condvar, Mutex};
use std::time::Duration;

/// With the names that gilrs has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    South, East, West, North,
    LeftTrigger, RightTrigger, LeftTrigger2, RightTrigger2,
    Select, Start, LeftThumb, RightThumb,
    DPadUp, DPadDown, DPadLeft, DPadRight,
}

/// A bit for each button in the order above, and the two sticks.
type State = (u32, [[f32; 2]; 2]);

static NOW : Mutex<State> = Mutex::new((0, [[0.0; 2]; 2]));
static CHANGED : Condvar = Condvar::new();

pub fn change(state : State) {
    *NOW.lock().unwrap() = state;
    CHANGED.notify_one();
}

/// How strong the gamepad shall rumble, if Java has not asked for that yet.
static KICK : Mutex<Option<f32>> = Mutex::new(None);
static KICKED : Condvar = Condvar::new();

/// The gamepad rumbles for a moment.
pub fn kick(strength : f32) {
    *KICK.lock().unwrap() = Some(strength);
    KICKED.notify_one();
}

/// Waits for the next kick and says how strong it is.
pub fn wait_for_kick() -> f32 {
    KICKED.wait_while(KICK.lock().unwrap(), |kick| kick.is_none()).unwrap().take().unwrap_or_default()
}

/// What it was after the last `wait`.
pub struct Pads(State);

impl Pads {
    pub fn open() -> Result<Pads, String> {
        Ok(Pads(State::default()))
    }

    /// Waits until the player does something, or for some time. Returns whether
    /// they did.
    pub fn wait(&mut self, time : Option<Duration>) -> bool {
        let (now, old) = (NOW.lock().unwrap(), self.0);
        self.0 = match time {
            Some(time) => *CHANGED.wait_timeout_while(now, time, |now| *now == old).unwrap().0,
            None => *CHANGED.wait_while(now, |now| *now == old).unwrap(),
        };
        self.0 != old
    }

    pub fn is_pressed(&self, button : Button) -> bool {
        self.0.0 >> button as u32 & 1 != 0
    }

    /// Where the left and the right stick are.
    pub fn sticks(&self) -> Vec<[[f32; 2]; 2]> {
        vec![self.0.1]
    }
}
