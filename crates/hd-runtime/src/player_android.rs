//! The same as `player.rs` for Android, where the Java part of the app asks for
//! the ROM and shows messages, see crates/hd-android.

use crate::prepare;
use hd_runtime::{Title, say};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{LazyLock, Mutex};
use winit::window::Window;

/// What the first page asks for: a ROM, or something with the files of a game.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wish {
    Rom,
    Import(Title),
    Export(Title),
    Patch(Title),
}

/// Only the first page is started without a ROM. It has a process of its own.
pub fn has_front() -> bool {
    std::env::var_os("HD_ROM").is_none()
}

/// The names are those in Start.java.
pub fn rom(title : Title) -> Option<PathBuf> {
    let path = folder().ok()?.join(match title {
        Title::HotelDusk => "game.nds",
        Title::LastWindow => "last-window.nds",
    });
    path.is_file().then_some(path)
}

/// Where the saved games of a game are, or will be.
pub fn save(title : Title) -> Option<PathBuf> {
    Some(rom(title)?.with_extension("sav"))
}

/// The game that was played last.
pub fn last() -> Option<Title> {
    let path = fs::read_to_string(folder().ok()?.join("rom.txt")).ok()?;
    hd_rom::TITLES.into_iter().find(|title| rom(*title).is_some_and(|rom| rom.to_str() == Some(&path)))
}

pub fn plays(path : &Path) {
    if let (Some(text), Ok(folder)) = (path.to_str(), folder()) {
        let _ = fs::write(folder.join("rom.txt"), text);
    }
}

/// What Java shall do for the first page, as `Start.java` counts it.
static WISHES : LazyLock<(Sender<i32>, Mutex<Receiver<i32>>)> = LazyLock::new(|| {
    let (sender, receiver) = channel();
    (sender, Mutex::new(receiver))
});

fn number(title : Title) -> i32 {
    (title == Title::LastWindow) as i32
}

/// Waits for the next wish.
pub fn wish() -> i32 {
    WISHES.1.lock().unwrap().recv().unwrap_or(0)
}

/// Java closes the first page.
pub fn quit() {
    let _ = WISHES.0.send(0);
}

/// Java starts the game in a process of its own.
pub fn play(title : Title) {
    let _ = WISHES.0.send(2 + number(title));
}

/// Java asks for the file. When that is done it leaves a message and says so.
pub fn fulfil(wish : Wish, _ : &Window) -> Option<String> {
    let _ = WISHES.0.send(match wish {
        Wish::Rom => 4,
        Wish::Import(title) => 6 + number(title),
        Wish::Export(title) => 8 + number(title),
        Wish::Patch(title) => 10 + number(title),
    });
    None
}

/// What Java or the game that has just ended has left for the player.
pub fn message() -> Option<String> {
    let folder = folder().ok()?;
    ["error.log", "message.txt"].into_iter().find_map(|name| {
        let file = folder.join(name);
        let text = fs::read_to_string(&file).ok()?;
        let _ = fs::remove_file(file);
        Some(text).filter(|text| !text.is_empty())
    })
}

pub fn open_folder() -> Result<(), String> {
    Ok(())
}

/// The folder of the app for all its files.
pub fn folder() -> Result<PathBuf, String> {
    std::env::var_os("HD_FILES").map(PathBuf::from).ok_or_else(|| say!("uygulamanın klasörü bilinmiyor", "the folder of the app was not found" | "der Ordner der App wurde nicht gefunden"))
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
    plays(&rom);
    Ok(Some(rom))
}

/// There the player goes back to the first page for that.
pub fn start(_ : Option<Title>) -> Result<(), String> {
    Ok(())
}

/// Leaves an error where the app looks for it when the game is over.
pub fn show(message : &str) {
    let _ = folder().map(|folder| fs::write(folder.join("error.log"), message));
}
