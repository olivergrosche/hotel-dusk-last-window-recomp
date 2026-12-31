//! What players need who start the program with a double click: a folder for
//! its files, a way to choose the ROM, and messages. Source of the calls:
//! docs.rs/rfd.

use crate::prepare;
use hd_runtime::{Title, say};
use hd_rom::TITLES;
use rfd::{FileDialog, MessageDialog, MessageLevel};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use winit::window::Window;

/// Where all files of the program go. RecompLauncher chooses the folder, so
/// that it can keep the saved games; otherwise it is next to the program.
pub fn folder() -> Result<PathBuf, String> {
    let folder = match std::env::var_os("RECOMPLAUNCHER_DATA") {
        Some(folder) => PathBuf::from(folder),
        None => std::env::current_exe().map_err(|e| say!("programın yeri bilinmiyor: {e}", "the folder of the program was not found: {e}" | "der Programmordner wurde nicht gefunden: {e}"))?.with_file_name("data"),
    };
    fs::create_dir_all(&folder).map_err(|e| say!("{} oluşturulamadı: {e}", "{} could not be made: {e}" | "{} ließ sich nicht anlegen: {e}", folder.display()))?;
    Ok(folder)
}

/// What the first page asks for: a ROM, or something with the files of a game.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wish {
    Rom,
    Import(Title),
    Export(Title),
    Patch(Title),
}

/// RecompLauncher has a page of its own.
pub fn has_front() -> bool {
    std::env::var_os("RECOMPLAUNCHER_DATA").is_none()
}

/// Where the program remembers the ROM of a game.
fn memo(folder : &Path, title : Title) -> PathBuf {
    folder.join(format!("rom-{}.txt", String::from_utf8_lossy(&title.code())))
}

/// The ROM of a game, if the player has chosen one and it is still there.
pub fn rom(title : Title) -> Option<PathBuf> {
    let path = PathBuf::from(fs::read_to_string(memo(&folder().ok()?, title)).ok()?);
    path.is_file().then_some(path)
}

/// Where the saved games of a game are, or will be.
pub fn save(title : Title) -> Option<PathBuf> {
    crate::save_file(&rom(title)?).ok()
}

/// The game that was played last.
pub fn last() -> Option<Title> {
    let path = fs::read_to_string(folder().ok()?.join("rom.txt")).ok()?;
    TITLES.into_iter().find(|title| rom(*title).is_some_and(|rom| rom.to_str() == Some(&path)))
}

/// Remembers a ROM for its game. Without that the player is only asked again.
fn remember(path : &Path, title : Title) {
    if let (Some(text), Ok(folder)) = (path.to_str(), folder()) {
        let _ = fs::write(memo(&folder, title), text);
    }
}

/// The game that starts now is the last one.
pub fn plays(path : &Path) {
    if let (Some(text), Ok(folder)) = (path.to_str(), folder()) {
        let _ = fs::write(folder.join("rom.txt"), text);
    }
}

/// Asks for the file and does what the first page wants. The answer is for the
/// player; None if they have closed the dialog.
pub fn fulfil(wish : Wish, window : &Window) -> Option<String> {
    let dialog = FileDialog::new().set_parent(window);
    let saves = |dialog : FileDialog| dialog.add_filter(say!("Kayıt", "Saved game" | "Spielstand"), &["sav"]);
    let result = match wish {
        Wish::Rom => {
            let title = say!("Hotel Dusk ya da Last Window ROM'unu seç (Avrupa sürümü)", "Choose your ROM of Hotel Dusk or Last Window (European version)" | "Wähle deine ROM von Hotel Dusk oder Last Window aus (europäische Fassung)");
            let path = dialog.set_title(title).add_filter("Nintendo DS ROM", &prepare::ROMS).pick_file()?;
            prepare::read_rom(&path).and_then(|rom| prepare::code(&rom)).and_then(|_| prepare::title(&path)).map(|title| {
                remember(&path, title);
                say!("Eklendi: {}", "Added: {}" | "Hinzugefügt: {}", title.name())
            })
        }
        Wish::Import(title) => {
            let from = saves(dialog).pick_file()?;
            import(&from, &save(title)?).map(|_| say!("Kayıt içeri alındı.", "The saved game was imported." | "Der Spielstand wurde importiert."))
        }
        Wish::Export(title) => {
            let from = save(title)?;
            let to = saves(dialog).set_file_name(from.file_name()?.to_string_lossy()).save_file()?;
            copy(&from, &to).map(|_| say!("Kayıt dışarı verildi.", "The saved game was exported." | "Der Spielstand wurde exportiert."))
        }
        Wish::Patch(title) => {
            let from = dialog.add_filter("BPS, IPS", &["bps", "ips"]).pick_file()?;
            let name = from.file_name()?.to_owned();
            crate::patch_folder(&rom(title)?, title).and_then(|folder| copy(&from, &folder.join(&name))).map(|_| say!("Eklendi: {}", "Added: {}" | "Hinzugefügt: {}", name.to_string_lossy()))
        }
    };
    Some(result.unwrap_or_else(|error| capital(&error)))
}

/// Errors are parts of sentences elsewhere. Here they stand alone.
fn capital(text : &str) -> String {
    let mut letters = text.chars();
    letters.next().into_iter().flat_map(char::to_uppercase).chain(letters).collect()
}

fn copy(from : &Path, to : &Path) -> Result<(), String> {
    // Windows empties a file that is copied to itself
    if from.canonicalize().ok().is_some_and(|from| to.canonicalize().is_ok_and(|to| from == to)) {
        return Ok(());
    }
    let copied = fs::copy(from, to).map_err(|e| say!("{} kopyalanamadı: {e}", "{} could not be copied: {e}" | "{} ließ sich nicht kopieren: {e}", from.display()));
    copied.map(|_| ())
}

/// Puts a saved game in the place of the old one, which stays with another name.
/// Only a complete file does that.
fn import(from : &Path, save : &Path) -> Result<(), String> {
    let (part, old) = (save.with_extension("part"), save.with_extension("sav.old"));
    let is_same = save.exists() && from.canonicalize().ok() == save.canonicalize().ok();
    if is_same {
        return Ok(());
    }
    copy(from, &part)?;
    if save.exists() {
        copy(save, &old)?;
    }
    fs::rename(&part, save).map_err(|e| say!("{} kopyalanamadı: {e}", "{} could not be copied: {e}" | "{} ließ sich nicht kopieren: {e}", from.display()))
}

/// Shows the folder with all files of the program.
pub fn open_folder() -> Result<(), String> {
    let program = if cfg!(windows) { "explorer" } else { "xdg-open" };
    Command::new(program).arg(folder()?).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// The ROM of the game that was played last or that is `wanted` now, or one that
/// the player chooses. None if they close the dialog.
pub fn choose_rom(wanted : Option<Title>) -> Result<Option<PathBuf>, String> {
    let folder = folder()?;
    let known = fs::read_to_string(wanted.map_or(folder.join("rom.txt"), |title| memo(&folder, title))).ok().map(PathBuf::from);
    let path = match known.filter(|path| path.is_file()) {
        Some(path) => path,
        None => {
            let title = match wanted {
                Some(title) => say!("{} ROM'unu seç (Avrupa sürümü)", "Choose your {} ROM (European version)" | "Wähle deine ROM von {} aus (europäische Fassung)", title.full_name()),
                None => say!("Hotel Dusk ya da Last Window ROM'unu seç (Avrupa sürümü)", "Choose your ROM of Hotel Dusk or Last Window (European version)" | "Wähle deine ROM von Hotel Dusk oder Last Window aus (europäische Fassung)"),
            };
            let Some(path) = FileDialog::new().set_title(title).add_filter("Nintendo DS ROM", &prepare::ROMS).pick_file() else {
                return Ok(None);
            };
            prepare::code(&prepare::read_rom(&path)?)?;
            path
        }
    };
    // Without the memos the dialog only comes again next time
    if let Ok(title) = prepare::title(&path) {
        remember(&path, title);
        plays(&path);
    }
    Ok(Some(path))
}

/// Starts the program again, with this game or with the first page.
pub fn start(title : Option<Title>) -> Result<(), String> {
    let args = title.map(|title| [crate::OTHER.to_string(), String::from_utf8_lossy(&title.code()).into_owned()]);
    let program = std::env::current_exe().and_then(|program| Command::new(program).args(args.into_iter().flatten()).spawn());
    program.map(|_| ()).map_err(|e| e.to_string())
}

/// Shows an error and waits until it is closed. Also keeps it in a file, which
/// can be sent to somebody who knows the program.
pub fn show(message : &str) {
    let file = folder().map(|folder| folder.join("error.log"));
    let kept = file.is_ok_and(|file| fs::write(file, message).is_ok());
    // A program that installs games reads the message, nobody closes a dialog
    if std::env::var_os("RECOMPLAUNCHER_DATA").is_some() {
        return;
    }
    let hint = say!("Bu mesaj data klasöründeki error.log dosyasında da var.", "This message is also saved in the file error.log in the data folder." | "Diese Meldung steht auch in der Datei error.log im Ordner data.");
    let hint = if kept { format!("\n\n{hint}") } else { String::new() };
    MessageDialog::new().set_level(MessageLevel::Error).set_title("Hotel Dusk / Last Window").set_description(format!("{message}{hint}")).show();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capital_letter() {
        assert_eq!(["", "das ist", "über"].map(capital), ["", "Das ist", "Über"]);
    }

    /// The saved game that was there before stays next to the new one.
    #[test]
    fn import_keeps_the_old_one() {
        let folder = std::env::temp_dir().join(format!("hd-import-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let (from, save) = (folder.join("new.sav"), folder.join("game.sav"));
        fs::write(&from, "new").unwrap();
        import(&from, &save).unwrap();
        assert_eq!(fs::read(&save).unwrap(), b"new");
        fs::write(&save, "old").unwrap();
        import(&from, &save).unwrap();
        assert_eq!([&save, &folder.join("game.sav.old")].map(|file| fs::read(file).unwrap()), [b"new", b"old"]);
        // The same file, and one that is not there, change nothing
        import(&save, &save).unwrap();
        assert!(import(&folder.join("none.sav"), &save).is_err());
        assert_eq!(fs::read(&save).unwrap(), b"new");
        fs::remove_dir_all(folder).unwrap();
    }
}
