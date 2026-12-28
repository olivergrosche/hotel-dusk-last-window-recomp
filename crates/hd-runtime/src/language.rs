//! The language of what the program itself says: English, German or Turkish. A PC
//! says which one, and so does a phone; the menu changes it. The
//! texts of the game come from the ROM, and what only helps to find errors in
//! the program stays Turkish.

use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Language {
    #[default]
    English,
    German,
    Turkish,
}

/// Each one with its short name, which is also that of the PC, and its own name.
pub const LANGUAGES : [(Language, &str, &str); 3] =
    [(Language::English, "en", "English"), (Language::German, "de", "Deutsch"), (Language::Turkish, "tr", "Türkçe")];

/// The place in `LANGUAGES`.
static LANGUAGE : AtomicU8 = AtomicU8::new(0);

pub fn set(language : Language) {
    LANGUAGE.store(language as u8, Relaxed);
}

pub fn get() -> Language {
    LANGUAGES[LANGUAGE.load(Relaxed) as usize].0
}

/// Takes the language of the PC. English for everybody who does not read one of the
/// others.
pub fn detect() {
    #[cfg(not(target_os = "android"))]
    let name = sys_locale::get_locale();
    // The Java part of the app says so
    #[cfg(target_os = "android")]
    let name = std::env::var("HD_LANGUAGE").ok();
    set(name.map(|name| of(&name)).unwrap_or_default());
}

/// Names of languages are like `tr` or `tr-TR`.
fn of(name : &str) -> Language {
    let short = name.split(['-', '_']).next().unwrap_or_default();
    LANGUAGES.iter().find(|language| language.1.eq_ignore_ascii_case(short)).map(|language| language.0).unwrap_or_default()
}

/// The text in the language of the player: `say!("{n} dosya", "{n} files" | "{n} Dateien")`.
/// All are at the same place, so that nobody changes only one of them. Without a
/// German one it is said in English.
#[macro_export]
macro_rules! say {
    ($turkish:literal, $english:literal | $german:literal $(, $argument:expr)* $(,)?) => {
        match $crate::language::get() {
            $crate::language::Language::English => format!($english $(, $argument)*),
            $crate::language::Language::German => format!($german $(, $argument)*),
            $crate::language::Language::Turkish => format!($turkish $(, $argument)*),
        }
    };
    ($turkish:literal, $english:literal $(, $argument:expr)* $(,)?) => {
        $crate::say!($turkish, $english | $english $(, $argument)*)
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_languages() {
        assert!(["tr", "tr-TR", "TR_cy.UTF-8"].into_iter().all(|name| of(name) == Language::Turkish));
        assert!(["de", "de-AT"].into_iter().all(|name| of(name) == Language::German));
        assert!(["en-US", "trv", "", "fr-TR"].into_iter().all(|name| of(name) == Language::English));
        // `get` relies on the order
        assert!(LANGUAGES.iter().enumerate().all(|(n, language)| language.0 as usize == n));
    }

    #[test]
    fn english_at_first() {
        let n = 3;
        assert_eq!(say!("{n} dosya {}", "{n} files {}" | "{n} Dateien {}", 'x'), "3 files x");
        assert_eq!(say!("{n} dosya {}", "{n} files {}", 'x'), "3 files x");
    }
}
