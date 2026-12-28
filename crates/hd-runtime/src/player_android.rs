//! The same as `player.rs` for Android, where the Java part of the app asks for
//! the ROM and shows messages, see crates/hd-android.

use crate::prepare;
use hd_runtime::{Title, say};
use std::fs;
use std::path::PathBuf;

/// The folder of the app for all its files.
pub fn folder() -> Result<PathBuf, String> {
    std::env::var_os("HD_FILES").map(PathBuf::from).ok_or_else(|| say!("uygulamanın klasörü bilinmiyor", "the folder of the app is not known" | "der Ordner der App ist nicht bekannt"))
}

/// The copy of the ROM that the app has made. Its first page asks which game to play.
pub fn choose_rom(_ : Option<Title>) -> Result<Option<PathBuf>, String> {
    let rom = folder()?.join(std::env::var_os("HD_ROM").unwrap_or("game.nds".into()));
    let known = prepare::read_rom(&rom).and_then(|data| prepare::code(&data));
    if let Err(error) = known {
        // The next start asks for another one
        let _ = fs::remove_file(rom);
        return Err(error);
    }
    Ok(Some(rom))
}

/// There the player goes back to the first page for that.
pub fn start(_ : Title) -> Result<(), String> {
    Ok(())
}

/// Leaves an error where the app looks for it when the game is over.
pub fn show(message : &str) {
    let _ = folder().map(|folder| fs::write(folder.join("error.log"), message));
}
