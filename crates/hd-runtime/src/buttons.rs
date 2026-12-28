//! Buttons on the screen, for devices without keys: next to the pages, for what
//! a finger on the touch screen of the console cannot do.

use crate::controls::Action;
use crate::screen::Place;
use hd_runtime::say;

/// A phone has no keys, but fingers.
pub const HAS_BUTTONS : bool = cfg!(target_os = "android");

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    Menu,
    Log,
    /// SELECT, with which Last Window shows the last message again.
    #[cfg(feature = "last-window")]
    Again,
    Fast,
    Blow,
    Lid,
}

/// Those on the left from top to bottom, then those on the right.
const SIDES : [&[Button]; 2] = [&[Button::Menu, Button::Log, #[cfg(feature = "last-window")] Button::Again], &[Button::Fast, Button::Blow, Button::Lid]];

impl Button {
    /// What it does as long as it is held.
    pub fn action(self) -> Option<Action> {
        match self {
            Button::Menu | Button::Log => None,
            #[cfg(feature = "last-window")]
            Button::Again => Some(Action::Button(1 << 2)),
            Button::Fast => Some(Action::Fast),
            Button::Blow => Some(Action::Blow),
            Button::Lid => Some(Action::Lid),
        }
    }

    pub fn label(self) -> String {
        match self {
            Button::Menu => say!("Menü", "Menu"),
            Button::Log => say!("Geçmiş", "Log"),
            #[cfg(feature = "last-window")]
            Button::Again => say!("Tekrar", "Again"),
            Button::Fast => say!("Hızlı", "Fast"),
            Button::Blow => say!("Üfle", "Blow"),
            Button::Lid => say!("Kapak", "Lid"),
        }
    }
}

/// Where a button is: its middle, and how far it goes to each side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub button : Button,
    pub middle : (f32, f32),
    pub half : (f32, f32),
}

/// All buttons in a window of this size, whose pages are at `place`. They are as
/// wide as the room next to the pages, but never too small for a finger; then
/// they cover a bit of the pages.
pub fn spots(window : (u32, u32), place : Place) -> Vec<Spot> {
    let (width, height) = (window.0 as f32, window.1 as f32);
    let half = (place.left * 0.42).clamp(height * 0.06, height * 0.1);
    let across = [half * 1.15, width - half * 1.15];
    let side = |(x, buttons) : (f32, &&[Button])| {
        let rows = buttons.iter().enumerate();
        rows.map(move |(row, &button)| Spot { button, middle : (x, half * 1.3 + row as f32 * half * 2.0), half : (half, half * 0.8) }).collect::<Vec<_>>()
    };
    across.into_iter().zip(&SIDES).flat_map(side).collect()
}

/// The button under a finger.
pub fn at(spots : &[Spot], (x, y) : (f32, f32)) -> Option<Button> {
    let is_in = |spot : &&Spot| (x - spot.middle.0).abs() <= spot.half.0 && (y - spot.middle.1).abs() <= spot.half.1;
    spots.iter().find(is_in).map(|spot| spot.button)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every button can be hit, all are inside of the window, and between the
    /// pages there is none.
    #[test]
    fn on_a_phone_and_a_tablet() {
        for window in [(2400, 1080), (1280, 720), (2048, 1536)] {
            let place = crate::screen::place((448, 256), window);
            let spots = spots(window, place);
            assert_eq!(spots.len(), SIDES[0].len() + SIDES[1].len());
            for spot in &spots {
                assert_eq!(at(&spots, spot.middle), Some(spot.button));
                assert!(spot.middle.0 >= spot.half.0 && spot.middle.0 + spot.half.0 <= window.0 as f32);
            }
            assert_eq!(at(&spots, (window.0 as f32 / 2.0, window.1 as f32 / 2.0)), None);
        }
    }
}
