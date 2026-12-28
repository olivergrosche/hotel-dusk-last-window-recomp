//! The gamepads of a PC. Source of the calls: docs.rs/gilrs.

pub use gilrs::Button;
use gilrs::{Axis, Gilrs};
use hd_runtime::say;
use std::time::Duration;

pub struct Pads(Gilrs);

impl Pads {
    pub fn open() -> Result<Pads, String> {
        Gilrs::new().map(Pads).map_err(|error| say!("gamepad kullanılamıyor: {error}", "no gamepads: {error}" | "keine Gamepads: {error}"))
    }

    /// Waits until the player does something, or for some time. Returns whether
    /// they did.
    pub fn wait(&mut self, time : Option<Duration>) -> bool {
        self.0.next_event_blocking(time).is_some()
    }

    /// The library keeps in mind what the events said.
    pub fn is_pressed(&self, button : Button) -> bool {
        self.0.gamepads().any(|(_, pad)| pad.is_pressed(button))
    }

    /// Where the left and the right stick of each gamepad are.
    pub fn sticks(&self) -> Vec<[[f32; 2]; 2]> {
        const AXES : [[Axis; 2]; 2] = [[Axis::LeftStickX, Axis::LeftStickY], [Axis::RightStickX, Axis::RightStickY]];
        self.0.gamepads().map(|(_, pad)| AXES.map(|stick| stick.map(|axis| pad.value(axis)))).collect()
    }
}
