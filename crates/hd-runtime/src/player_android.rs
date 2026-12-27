//! The same as `player.rs` for Android, where the Java part of the app asks for
//! the ROM and shows messages, see crates/hd-android.

use crate::prepare;
use hd_runtime::say;
use std::fs;
use std::path::PathBuf;

/// The folder of the app for all its files.
pub fn folder() -> Result<PathBuf, String> {
    std::env::var_os("HD_FILES").map(PathBuf::from).ok_or_else(|| say!("uygulamanın klasörü bilinmiyor", "the folder of the app is not known"))
}

/// The copy of the ROM that the app has made.
pub fn choose_rom() -> Result<Option<PathBuf>, String> {
    let rom = folder()?.join("game.nds");
    let known = prepare::read_rom(&rom).and_then(|data| prepare::code(&data));
    if let Err(error) = known {
        // The next start asks for another one
        let _ = fs::remove_file(rom);
        return Err(error);
    }
    Ok(Some(rom))
}

/// Leaves an error where the app looks for it when the game is over.
pub fn show(message : &str) {
    let _ = folder().map(|folder| fs::write(folder.join("error.log"), message));
}
