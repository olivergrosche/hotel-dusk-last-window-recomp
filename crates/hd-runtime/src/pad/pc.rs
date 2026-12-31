//! The gamepads of a PC. Source of the calls: docs.rs/gilrs.

use super::KICK;
pub use gilrs::Button;
use gilrs::ff::{BaseEffect, BaseEffectType, Effect, EffectBuilder, Repeat, Replay, Ticks};
use gilrs::{Axis, GamepadId, Gilrs};
use hd_runtime::say;
use std::sync::Mutex;
use std::time::Duration;

pub struct Pads {
    pads : Gilrs,
    /// Those that can rumble.
    rumbling : Vec<GamepadId>,
}

/// Of the strongest kick, for both motors. The most is 65535.
const STRENGTH : u16 = 50_000;

/// The kick, for the gamepads that are there.
static EFFECT : Mutex<Option<Effect>> = Mutex::new(None);

/// The gamepads rumble for a moment.
pub fn kick(strength : f32) {
    if let Some(effect) = &*EFFECT.lock().unwrap() {
        // Without it the game goes on
        let _ = effect.set_gain(strength).and_then(|_| effect.play());
    }
}

impl Pads {
    pub fn open() -> Result<Pads, String> {
        let pads = Gilrs::new().map_err(|error| say!("gamepad kullanılamıyor: {error}", "no gamepads: {error}" | "keine Gamepads: {error}"))?;
        let mut pads = Pads { pads, rumbling : Vec::new() };
        pads.find_rumbling();
        Ok(pads)
    }

    /// Waits until the player does something, or for some time. Returns whether
    /// they did.
    pub fn wait(&mut self, time : Option<Duration>) -> bool {
        let has_event = self.pads.next_event_blocking(time).is_some();
        if has_event {
            self.find_rumbling();
        }
        has_event
    }

    /// Gamepads come and go.
    fn find_rumbling(&mut self) {
        let found : Vec<GamepadId> = self.pads.gamepads().filter(|(_, pad)| pad.is_ff_supported()).map(|(id, _)| id).collect();
        if found == self.rumbling {
            return;
        }
        let time = Ticks::from_ms(KICK.as_millis() as u32);
        let kick = |kind| BaseEffect { kind, scheduling : Replay { play_for : time, ..Replay::default() }, ..BaseEffect::default() };
        let effect = EffectBuilder::new()
            .add_effect(kick(BaseEffectType::Strong { magnitude : STRENGTH }))
            .add_effect(kick(BaseEffectType::Weak { magnitude : STRENGTH }))
            .repeat(Repeat::For(time))
            .gamepads(&found)
            .finish(&mut self.pads);
        *EFFECT.lock().unwrap() = effect.inspect_err(|error| eprintln!("rumble: {error}")).ok();
        self.rumbling = found;
    }

    /// The library keeps in mind what the events said.
    pub fn is_pressed(&self, button : Button) -> bool {
        self.pads.gamepads().any(|(_, pad)| pad.is_pressed(button))
    }

    /// Where the left and the right stick of each gamepad are.
    pub fn sticks(&self) -> Vec<[[f32; 2]; 2]> {
        const AXES : [[Axis; 2]; 2] = [[Axis::LeftStickX, Axis::LeftStickY], [Axis::RightStickX, Axis::RightStickY]];
        self.pads.gamepads().map(|(_, pad)| AXES.map(|stick| stick.map(|axis| pad.value(axis)))).collect()
    }
}
