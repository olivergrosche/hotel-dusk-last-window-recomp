//! Buttons on the screen, for devices without keys: next to the pages, for what
//! a finger on the touch screen of the console cannot do.

use crate::controls::Action;
use crate::screen::Place;
use hd_runtime::{Title, say};

/// A phone has no keys, but fingers.
pub const HAS_BUTTONS : bool = cfg!(target_os = "android");

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    Menu,
    Log,
    /// SELECT, with which Last Window shows the last message again.
    Again,
    Fast,
    Blow,
    Lid,
}

/// Those on the left from top to bottom, then those on the right.
fn sides(title : Title) -> [&'static [Button]; 2] {
    let left : &[Button] = match title {
        Title::HotelDusk => &[Button::Menu, Button::Log],
        Title::LastWindow => &[Button::Menu, Button::Log, Button::Again],
    };
    [left, &[Button::Fast, Button::Blow, Button::Lid]]
}

impl Button {
    /// What it does as long as it is held.
    pub fn action(self) -> Option<Action> {
        match self {
            Button::Menu | Button::Log => None,
                    Button::Again => Some(Action::Button(1 << 2)),
            Button::Fast => Some(Action::Fast),
            Button::Blow => Some(Action::Blow),
            Button::Lid => Some(Action::Lid),
        }
    }

    pub fn label(self) -> String {
        match self {
            Button::Menu => say!("Menü", "Menu" | "Menü"),
            Button::Log => say!("Geçmiş", "Log" | "Verlauf"),
                    Button::Again => say!("Tekrar", "Again" | "Nochmal"),
            Button::Fast => say!("Hızlı", "Fast" | "Schnell"),
            Button::Blow => say!("Üfle", "Blow" | "Pusten"),
            Button::Lid => say!("Kapak", "Lid" | "Klappe"),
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
pub fn spots(title : Title, window : (u32, u32), place : Place) -> Vec<Spot> {
    let (width, height) = (window.0 as f32, window.1 as f32);
    let half = (place.left * 0.42).clamp(height * 0.06, height * 0.1);
    let across = [half * 1.15, width - half * 1.15];
    let side = |(x, buttons) : (f32, &'static [Button])| {
        let rows = buttons.iter().enumerate();
        rows.map(move |(row, &button)| Spot { button, middle : (x, half * 1.3 + row as f32 * half * 2.0), half : (half, half * 0.8) }).collect::<Vec<_>>()
    };
    across.into_iter().zip(sides(title)).flat_map(side).collect()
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
        let windows = [(2400, 1080), (1280, 720), (2048, 1536)];
        for (title, window) in hd_rom::TITLES.into_iter().flat_map(|title| windows.map(|window| (title, window))) {
            let place = crate::screen::place((448, 256), window);
            let spots = spots(title, window, place);
            assert_eq!(spots.len(), if title == Title::HotelDusk { 5 } else { 6 });
            for spot in &spots {
                assert_eq!(at(&spots, spot.middle), Some(spot.button));
                assert!(spot.middle.0 >= spot.half.0 && spot.middle.0 + spot.half.0 <= window.0 as f32);
            }
            assert_eq!(at(&spots, (window.0 as f32 / 2.0, window.1 as f32 / 2.0)), None);
        }
    }
}
