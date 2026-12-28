/// The games that the program knows. Only the European versions: every other one
/// has its functions in other places.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Title {
    #[default]
    HotelDusk,
    LastWindow,
}

pub const TITLES : [Title; 2] = [Title::HotelDusk, Title::LastWindow];

impl Title {
    /// The game code in the header of the ROM.
    pub fn code(self) -> [u8; 4] {
        match self {
            Title::HotelDusk => *b"AWIP",
            Title::LastWindow => *b"YLUP",
        }
    }

    /// The game of a ROM, from its first bytes.
    pub fn of(rom : &[u8]) -> Option<Title> {
        let code = crate::game_code(rom)?;
        TITLES.into_iter().find(|title| title.code() == code)
    }

    /// The short name, for the window.
    pub fn name(self) -> &'static str {
        match self {
            Title::HotelDusk => "Hotel Dusk",
            Title::LastWindow => "Last Window",
        }
    }

    pub fn full_name(self) -> &'static str {
        match self {
            Title::HotelDusk => "Hotel Dusk: Room 215",
            Title::LastWindow => "Last Window: The Secret of Cape West",
        }
    }

    pub fn other(self) -> Title {
        match self {
            Title::HotelDusk => Title::LastWindow,
            Title::LastWindow => Title::HotelDusk,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn found_by_the_code() {
        let rom = |code : &[u8; 4]| [&[0; 12][..], code].concat();
        assert_eq!([b"AWIP", b"YLUP", b"AWIE"].map(|code| Title::of(&rom(code))), [Some(Title::HotelDusk), Some(Title::LastWindow), None]);
        assert!(TITLES.iter().all(|title| title.other() != *title && title.other().other() == *title));
        assert_eq!(Title::of(&[0; 5]), None);
    }
}
