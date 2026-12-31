//! Gets the game ready on the PC of the player: translates the code in their
//! ROM and makes a library of it with the small C compiler that lies next to
//! the program. Nothing of this may ever be given to others.

use hd_recomp::modules::Module;
use hd_runtime::{Title, say};
use hd_rom::TITLES;
use std::fs::{self, File};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{Cursor, Read, Seek};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use zip::ZipArchive;

/// The translated code. RecompLauncher knows the first name.
/// Each game has its own, so that changing between them does not take long.
fn names(title : Title) -> (&'static str, &'static str) {
    match title {
        Title::HotelDusk => (if cfg!(target_os = "android") { "game.so" } else { "game.dll" }, "game.txt"),
        Title::LastWindow => (if cfg!(target_os = "android") { "last-window.so" } else { "last-window.dll" }, "last-window.txt"),
    }
}

/// Folder of the compiler, next to the program.
#[cfg_attr(target_os = "android", allow(dead_code))]
const COMPILER : &str = "tcc";

/// Parts of the runtime that are compiled together with the game.
const SOURCES : [(&str, &str); 2] = [
    ("hd_runtime.h", include_str!("../include/hd_runtime.h")),
    ("hd_library.c", include_str!("../include/hd_library.c")),
];

/// The code in a ROM and where it starts.
pub struct Code {
    pub title : Title,
    modules : Vec<Module>,
    entry : u32,
}

/// The code, or why the ROM cannot be used.
pub fn code(rom : &[u8]) -> Result<Code, String> {
    let title = known(rom)?;
    let (modules, entry) = hd_recomp::code(rom).map_err(|e| {
        eprintln!("{e}");
        say!("ROM dosyası bozuk", "the ROM file is damaged" | "die ROM-Datei ist beschädigt")
    })?;
    Ok(Code { title, modules, entry })
}

/// The game of a ROM, or why it cannot be used. The first bytes are enough.
fn known(rom : &[u8]) -> Result<Title, String> {
    if let Some(title) = Title::of(rom) {
        return Ok(title);
    }
    // The last letter is the region
    let code = hd_rom::game_code(rom).unwrap_or_default();
    match TITLES.into_iter().find(|title| title.code()[..3] == code[..3]) {
        Some(title) => Err(say!(
            "bu ROM {} oyununun başka bir bölge sürümü, Avrupa sürümü ({}) gerekiyor",
            "this is {} for another region, you need the European version ({})" | "das ist {} für eine andere Region, du brauchst die europäische Fassung ({})",
            title.full_name(), String::from_utf8_lossy(&title.code())
        )),
        None => Err(say!("bu dosya Hotel Dusk ya da Last Window ROM'u değil", "this is not a ROM of Hotel Dusk or Last Window" | "diese Datei ist keine ROM von Hotel Dusk oder Last Window")),
    }
}

/// The library for the code of a ROM, in the folder `dir`. If it is not there
/// yet it is made, which takes some seconds; `progress` gets the part that is
/// done and what comes now.
pub fn library(Code { title, modules, entry } : Code, dir : &Path, progress : impl Fn(f32, &str)) -> Result<PathBuf, String> {
    let program = program()?;
    // Copies of the saved games leave out what is in a folder with this name
    let dir = dir.join("cache");
    // RecompLauncher waits for a file whose name it knows, so what the library
    // belongs to is in a file of its own
    let (name, note) = names(title);
    let (library, note) = (dir.join(name), dir.join(note));

    // Another program or other code needs another library. Texts and pictures
    // of the ROM may change
    let mut hasher = DefaultHasher::new();
    read(&program)?.hash(&mut hasher);
    modules.iter().for_each(|module| (module.overlay, module.base, &module.code).hash(&mut hasher));
    let key = format!("{:016x}", hasher.finish());
    if library.exists() && fs::read_to_string(&note).is_ok_and(|text| text == key) {
        progress(1.0, "Already built"); // words that RecompLauncher knows
        return Ok(library);
    }

    let work = dir.join("work");
    progress(0.1, &say!("Oyunun kodu çevriliyor", "Translating the game" | "Das Spiel wird übersetzt"));
    clear(&work)?;
    let done = hd_recomp::translate::translate(hd_recomp::translate::game(title), &modules, entry, &work)?;
    // These run from the memory, one instruction at a time
    eprintln!("{} fonksiyon çevrilemedi", done.missing);
    for (name, content) in SOURCES {
        hd_recomp::extract::write(&work.join(name), content.as_bytes())?;
    }
    progress(0.6, &say!("Çevrilen kod derleniyor", "Compiling the translated code" | "Der übersetzte Code wird kompiliert"));
    let made = compile(&work, &program, name)?;

    // Only a complete library gets its name, and the note comes last. The old
    // library cannot be replaced while another window plays with it
    let error = |e| say!("{} yazılamadı: {e}", "{} could not be written: {e}" | "{} ließ sich nicht schreiben: {e}", library.display());
    let _ = fs::remove_file(&note);
    fs::rename(&made, &library).and_then(|_| fs::write(&note, key)).map_err(error)?;
    let _ = fs::remove_dir_all(&work);
    progress(1.0, &say!("Hazır", "Ready" | "Fertig"));
    Ok(library)
}

/// The file of the program itself.
#[cfg(not(target_os = "android"))]
fn program() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| say!("programın yeri bilinmiyor: {e}", "the folder of the program was not found: {e}" | "der Programmordner wurde nicht gefunden: {e}"))
}

/// The folder where Android puts the libraries of the app. Only there an app may
/// have programs that it runs: developer.android.com, "Behavior changes: apps
/// targeting API 29+", "Removed execute permission for app home directory".
#[cfg(target_os = "android")]
fn program() -> Result<PathBuf, String> {
    let folder = std::env::var_os("HD_LIBRARIES").ok_or_else(|| say!("uygulamanın klasörü bilinmiyor", "the folder of the app was not found" | "der Ordner der App wurde nicht gefunden"))?;
    Ok(Path::new(&folder).join("libhoteldusk.so"))
}

/// The compiler for the folder `work`. It cannot cope with every letter in a
/// path, but with short names, so it is copied there with its files.
#[cfg(not(target_os = "android"))]
fn compiler(work : &Path, program : &Path) -> Result<Command, String> {
    copy(&program.with_file_name(COMPILER), work)?;
    let mut command = Command::new(work.join("tcc.exe"));
    command.args(["-B.", "-Iinclude", "-Llib"]);
    Ok(command)
}

/// Here the compiler is called like a library, or Android would not unpack it. It
/// needs no files but one.
#[cfg(target_os = "android")]
fn compiler(work : &Path, program : &Path) -> Result<Command, String> {
    const STDINT : &str = "typedef signed char int8_t; typedef short int16_t; typedef int int32_t; typedef long long int64_t;
typedef unsigned char uint8_t; typedef unsigned short uint16_t; typedef unsigned int uint32_t; typedef unsigned long long uint64_t;
";
    hd_recomp::extract::write(&work.join("stdint.h"), format!("#pragma once\n{STDINT}").as_bytes())?;
    let mut command = Command::new(program.with_file_name("libtcc.so"));
    // There every function is visible for the program
    command.args(["-nostdlib", "-D__declspec(x)="]);
    Ok(command)
}

/// Runs the compiler in the folder `work`, which has all files.
fn compile(work : &Path, program : &Path, name : &str) -> Result<PathBuf, String> {
    let list = fs::read_to_string(work.join("files.txt")).map_err(|e| say!("files.txt okunamadı: {e}", "files.txt could not be read: {e}" | "files.txt ließ sich nicht lesen: {e}"))?;
    let mut command = compiler(work, program)?;
    command.args(["-I.", "-shared", "-DHD_LIBRARY", "-o", name, "hd_library.c"]);
    command.args(list.lines()).current_dir(work).stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW : u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let output = command.output().map_err(|e| say!("derleyici çalıştırılamadı: {e}", "the compiler could not be started: {e}" | "der Compiler ließ sich nicht starten: {e}"))?;
    if !output.status.success() {
        let text = String::from_utf8_lossy(&output.stderr);
        let text = text.lines().take(9).collect::<Vec<_>>().join("\n");
        return Err(say!("çevrilen kod derlenemedi:\n{text}", "the translated code could not be compiled:\n{text}" | "der übersetzte Code ließ sich nicht kompilieren:\n{text}"));
    }
    Ok(work.join(name))
}

/// The files that can hold the game.
#[cfg(not(target_os = "android"))]
pub const ROMS : [&str; 2] = ["nds", "zip"];

/// Reads a ROM, also out of a zip: the first file in there that is one.
pub fn read_rom(path : &Path) -> Result<Vec<u8>, String> {
    let data = read(path)?;
    if !data.starts_with(b"PK") {
        return Ok(data);
    }
    unpack(Cursor::new(&data), MAX_ROM).map_err(|e| say!("{} açılamadı: {e}", "{} could not be unpacked: {e}" | "{} ließ sich nicht entpacken: {e}", path.display()))
}

/// The game of a ROM. Reads only the start of the file.
pub fn title(path : &Path) -> Result<Title, String> {
    let error = |e : std::io::Error| say!("{} okunamadı: {e}", "{} could not be read: {e}" | "{} ließ sich nicht lesen: {e}", path.display());
    let mut start = Vec::new();
    File::open(path).and_then(|file| file.take(START).read_to_end(&mut start)).map_err(error)?;
    if start.starts_with(b"PK") {
        start = unpack(File::open(path).map_err(error)?, START).map_err(|e| say!("{} açılamadı: {e}", "{} could not be unpacked: {e}" | "{} ließ sich nicht entpacken: {e}", path.display()))?;
    }
    known(&start)
}

/// The game code is in the first bytes of a ROM.
const START : u64 = 0x20;
/// The largest cards of the console; the size in a zip may be a lie.
const MAX_ROM : u64 = 512 << 20;

/// The ROM in a zip, but not more bytes than `most`. Source of the calls: docs.rs/zip.
fn unpack(data : impl Read + Seek, most : u64) -> Result<Vec<u8>, String> {
    let mut archive = ZipArchive::new(data).map_err(|e| e.to_string())?;
    for number in 0..archive.len() {
        let file = archive.by_index(number).map_err(|e| e.to_string())?;
        if !file.name().is_ok_and(|name| name.to_lowercase().ends_with(".nds")) {
            continue;
        }
        let mut rom = Vec::new();
        file.take(most).read_to_end(&mut rom).map_err(|e| e.to_string())?;
        return Ok(rom);
    }
    Err(say!("içinde .nds dosyası yok", "the zip file contains no .nds file" | "die Zip-Datei enthält keine .nds-Datei"))
}

pub fn read(path : &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|e| say!("{} okunamadı: {e}", "{} could not be read: {e}" | "{} ließ sich nicht lesen: {e}", path.display()))
}

/// An empty folder with this name.
fn clear(dir : &Path) -> Result<(), String> {
    let result = if dir.exists() { fs::remove_dir_all(dir) } else { Ok(()) };
    result.and_then(|_| fs::create_dir_all(dir)).map_err(|e| say!("{} hazırlanamadı: {e}", "{} could not be made: {e}" | "{} ließ sich nicht anlegen: {e}", dir.display()))
}

/// Copies what is in the folder `from`, also in folders inside of it.
#[cfg_attr(target_os = "android", allow(dead_code))]
fn copy(from : &Path, to : &Path) -> Result<(), String> {
    let error = |e| say!("{} kopyalanamadı: {e}", "{} could not be copied: {e}" | "{} ließ sich nicht kopieren: {e}", from.display());
    fs::create_dir_all(to).map_err(error)?;
    for entry in fs::read_dir(from).map_err(error)? {
        let entry = entry.map_err(error)?;
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target).map_err(error)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// Another game and another region get an explanation of their own.
    #[test]
    fn only_the_known_rom() {
        let rom = |code : &[u8]| [&[0; 12], code, &[0; 16]].concat();
        assert_eq!(known(&rom(b"AWIP")), Ok(Title::HotelDusk));
        assert!([b"AWIE", b"YLUE"].iter().all(|code| known(&rom(*code)).unwrap_err().contains("another region")));
        assert!(known(&rom(b"ABCP")).unwrap_err().contains("not a ROM"));
        assert!(known(&[0; 5]).is_err());
        // Right game, but the rest of the file is missing
        assert!(code(&rom(b"AWIP")).is_err_and(|e| e.contains("damaged")));
    }

    /// The ROM is found in a zip behind another file, and only there.
    #[test]
    fn rom_in_a_zip() {
        let zip = |names : [&str; 2]| {
            let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
            for name in names {
                writer.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
                writer.write_all(name.repeat(100).as_bytes()).unwrap();
            }
            writer.finish().unwrap().into_inner()
        };
        let found = |names, most| unpack(Cursor::new(zip(names)), most);
        assert_eq!(found(["read.me", "x/Game.NDS"], MAX_ROM), Ok("x/Game.NDS".repeat(100).into_bytes()));
        assert_eq!(found(["read.me", "x/Game.NDS"], 6), Ok(b"x/Game".to_vec()));
        assert!(found(["read.me", "nds"], MAX_ROM).is_err_and(|e| e.contains(".nds")));
        assert!(unpack(Cursor::new(b"PK"), MAX_ROM).is_err());
    }

    /// Folders are copied with what is in them, and emptied.
    #[test]
    fn folders() {
        let dir = std::env::temp_dir().join(format!("hd-prepare-{}", std::process::id()));
        clear(&dir.join("from/inside")).unwrap();
        fs::write(dir.join("from/inside/file"), "x").unwrap();
        copy(&dir.join("from"), &dir.join("to")).unwrap();
        assert_eq!(fs::read_to_string(dir.join("to/inside/file")).unwrap(), "x");
        clear(&dir).unwrap();
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        fs::remove_dir_all(dir).unwrap();
    }
}
