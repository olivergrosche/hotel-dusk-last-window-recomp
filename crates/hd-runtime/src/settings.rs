//! The settings the owner of the console enters in its menu. Source: GBATEK,
//! "DS Firmware User Settings".

use crate::Memory;

/// Where the console leaves the settings for the game.
const SETTINGS : u32 = 0x027F_FC80;
const SIZE : usize = 0x70;

const NAME : &str = "Player";
/// Bits 10-15 say that the settings were entered.
const COMPLETE : u16 = 0xFC00;

/// The languages in the European version of the game, with their numbers in
/// the settings of the console.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum GameLanguage {
    #[default]
    English = 1,
    French,
    German,
    Italian,
    Spanish,
}

/// Each one with a short name for files and its own name for the player.
pub const GAME_LANGUAGES : [(GameLanguage, &str, &str); 5] = [
    (GameLanguage::English, "en", "English"),
    (GameLanguage::French, "fr", "Français"),
    (GameLanguage::German, "de", "Deutsch"),
    (GameLanguage::Italian, "it", "Italiano"),
    (GameLanguage::Spanish, "es", "Español"),
];

/// The touch panel measures positions in this many steps per pixel. The value
/// is our choice; the game converts with the two points in the settings.
pub const STEPS_PER_PIXEL : u16 = 16;

/// Fills in defaults, since there is no console to take them from. Only the
/// language is chosen by the player.
pub fn write(mem : &mut Memory, language : GameLanguage) {
    let mut settings = [0; SIZE];
    let mut put = |at : usize, bytes : &[u8]| settings[at..at + bytes.len()].copy_from_slice(bytes);
    put(0, &[5, 0, 0, 1, 1]); // version, unused, colour, birthday on 1 January
    for (n, unit) in NAME.encode_utf16().enumerate() {
        put(6 + 2 * n, &unit.to_le_bytes());
    }
    put(0x1A, &[NAME.encode_utf16().count() as u8]);
    // Two points of the panel, each measured and in pixels
    for (at, x, y) in [(0x58, 16, 16), (0x5E, 240, 176)] {
        put(at, &(x as u16 * STEPS_PER_PIXEL).to_le_bytes());
        put(at + 2, &(y as u16 * STEPS_PER_PIXEL).to_le_bytes());
        put(at + 4, &[x, y]);
    }
    put(0x64, &(COMPLETE | language as u16).to_le_bytes());
    mem.load(SETTINGS, &settings);
    mem.script.divides_words = language != GameLanguage::English;
}
