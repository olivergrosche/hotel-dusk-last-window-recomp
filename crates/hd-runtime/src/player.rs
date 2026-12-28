//! What players need who start the program with a double click: a folder for
//! its files, a way to choose the ROM, and messages. Source of the calls:
//! docs.rs/rfd.

use crate::prepare;
use hd_runtime::{Title, say};
use rfd::{FileDialog, MessageDialog, MessageLevel};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

/// Where all files of the program go. RecompLauncher chooses the folder, so
/// that it can keep the saved games; otherwise it is next to the program.
pub fn folder() -> Result<PathBuf, String> {
    let folder = match std::env::var_os("RECOMPLAUNCHER_DATA") {
        Some(folder) => PathBuf::from(folder),
        None => std::env::current_exe().map_err(|e| say!("programın yeri bilinmiyor: {e}", "the program does not know where it is: {e}" | "das Programm weiß nicht, wo es liegt: {e}"))?.with_file_name("data"),
    };
    fs::create_dir_all(&folder).map_err(|e| say!("{} oluşturulamadı: {e}", "{} could not be made: {e}" | "{} ließ sich nicht anlegen: {e}", folder.display()))?;
    Ok(folder)
}

/// The ROM of the game that was played last or that is `wanted` now, or one that
/// the player chooses. None if they close the dialog.
pub fn choose_rom(wanted : Option<Title>) -> Result<Option<PathBuf>, String> {
    let folder = folder()?;
    // The last one, and one for each game
    let last = folder.join("rom.txt");
    let memo = |title : Title| folder.join(format!("rom-{}.txt", String::from_utf8_lossy(&title.code())));
    let known = fs::read_to_string(wanted.map_or(last.clone(), memo)).ok().map(PathBuf::from);
    let path = match known.filter(|path| path.is_file()) {
        Some(path) => path,
        None => {
            let title = match wanted {
                Some(title) => say!("{} ROM'unu seç (Avrupa sürümü)", "Choose your {} ROM (European version)" | "Wähle deine ROM von {} (europäische Fassung)", title.full_name()),
                None => say!("Hotel Dusk ya da Last Window ROM'unu seç (Avrupa sürümü)", "Choose your ROM of Hotel Dusk or Last Window (European version)" | "Wähle deine ROM von Hotel Dusk oder Last Window (europäische Fassung)"),
            };
            let Some(path) = FileDialog::new().set_title(title).add_filter("Nintendo DS ROM", &prepare::ROMS).pick_file() else {
                return Ok(None);
            };
            prepare::code(&prepare::read_rom(&path)?)?;
            path
        }
    };
    // Without the memos the dialog only comes again next time
    if let (Some(text), Ok(title)) = (path.to_str(), prepare::title(&path)) {
        let _ = fs::write(last, text);
        let _ = fs::write(memo(title), text);
    }
    Ok(Some(path))
}

/// Starts the program again with this game.
pub fn start(title : Title) -> Result<(), String> {
    let code = String::from_utf8_lossy(&title.code()).into_owned();
    let program = std::env::current_exe().and_then(|program| Command::new(program).args([crate::OTHER, &code]).spawn());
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
    let hint = say!("Bu mesaj data klasöründeki error.log dosyasında da var.", "You also find this message in the file error.log in the folder data." | "Diese Meldung steht auch in der Datei error.log im Ordner data.");
    let hint = if kept { format!("\n\n{hint}") } else { String::new() };
    MessageDialog::new().set_level(MessageLevel::Error).set_title("Hotel Dusk / Last Window").set_description(format!("{message}{hint}")).show();
}
