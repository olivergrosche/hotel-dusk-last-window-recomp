//! Keeps patches up to date. The author of a BPS file can write something about
//! it into the file. If that begins with a link, the newest version of the patch
//! is there. Without such a patch the program never goes online for this.
//!
//! The game does not wait: a new patch counts from the next start. Whatever goes
//! wrong, the old patch stays.
//!
//! Sources: docs.rs/ureq; `bps_spec.md` in github.com/Alcaro/Flips.

use crate::{patch, prepare};
use hd_runtime::say;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

/// What the player should know about it, once there is something.
pub type News = Arc<OnceLock<String>>;

/// A BPS file ends with the sums of the ROM, of the result and of itself. Two
/// patches with the same ones are the same.
const SUMS : u64 = 12;

/// Much more than a translation needs.
const MAX_SIZE : u64 = 64 << 20;

/// For everything that one request does.
const PATIENCE : Duration = Duration::from_secs(300);

/// Where new patches come from. The tests have one of their own.
trait Server {
    /// The last bytes of the file, if the server can give them alone.
    fn sums(&self, link : &str) -> Option<Vec<u8>>;
    fn file(&self, link : &str) -> Result<Vec<u8>, String>;
}

impl Server for Agent {
    fn sums(&self, link : &str) -> Option<Vec<u8>> {
        // The server of GitHub does not know "the last 12 bytes", so the size
        // comes first
        let head = self.head(link).call().ok()?;
        let size : u64 = head.headers().get("content-length")?.to_str().ok()?.parse().ok()?;
        let range = format!("bytes={}-{}", size.checked_sub(SUMS)?, size - 1);
        let mut part = self.get(link).header("Range", range).call().ok()?;
        part.body_mut().with_config().limit(SUMS).read_to_vec().ok()
    }

    fn file(&self, link : &str) -> Result<Vec<u8>, String> {
        let mut answer = self.get(link).call().map_err(|e| e.to_string())?;
        answer.body_mut().with_config().limit(MAX_SIZE).read_to_vec().map_err(|e| e.to_string())
    }
}

fn server() -> Agent {
    // Windows knows the certificates of the PC, also those of virus scanners
    // that look into every connection
    #[cfg(not(target_os = "android"))]
    let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier);
    // It is called deprecated because it cannot resist quantum computers. The one
    // that can needs more tools to build, and nothing here is secret
    #[cfg(target_os = "android")]
    #[allow(deprecated)]
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::WebPki)
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()));
    Agent::config_builder().https_only(true).timeout_global(Some(PATIENCE)).tls_config(tls.build()).build().new_agent()
}

/// Looks for new patches while the game runs.
pub fn watch(rom : PathBuf, folder : PathBuf, news : News) {
    let links = links(&folder);
    if links.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        let server = server();
        // The same as at the next start, so that the game surely starts with it
        let works = |target : &Path, new : &[u8]| {
            let rom = patch::apply_with(prepare::read_rom(&rom)?, target, new)?;
            prepare::code(&rom).map(|_| ())
        };
        let texts : Vec<_> = links.iter().filter_map(|(file, link)| report(file, renew(file, link, &server, works))).collect();
        if !texts.is_empty() {
            let _ = news.set(texts.join("\n"));
        }
    });
}

/// The patches with a link in them, and the link.
fn links(folder : &Path) -> Vec<(PathBuf, String)> {
    let with_link = |path : PathBuf| {
        let link = link(patch::about(&fs::read(&path).ok()?)?)?;
        Some((path, link))
    };
    patch::patches(folder).into_iter().filter_map(with_link).collect()
}

/// Other programs may write something else there, but nothing that begins with a
/// link.
fn link(about : &[u8]) -> Option<String> {
    let first = str::from_utf8(about).ok()?.split_whitespace().next()?;
    first.starts_with("https://").then(|| first.to_string())
}

/// Why there is no new patch.
#[derive(Debug, PartialEq)]
enum Trouble {
    /// Often there is just no internet, which the player knows.
    Offline(String),
    Unusable(String),
}

/// What the player reads about it.
fn report(file : &Path, result : Result<bool, Trouble>) -> Option<String> {
    let name = file.file_stem().unwrap_or_default().to_string_lossy();
    match result {
        Ok(true) => Some(say!("{name} güncellendi. Yeni hali için oyunu yeniden başlat.", "{name} was updated. Restart the game to use it.")),
        Ok(false) => None,
        Err(Trouble::Offline(reason)) => {
            eprintln!("{}", say!("{name} için güncelleme aranamadı: {reason}", "could not look for an update of {name}: {reason}"));
            None
        }
        Err(Trouble::Unusable(reason)) => Some(say!("{name} güncellenemedi: {reason}", "{name} could not be updated: {reason}")),
    }
}

/// Gets the newest version of a patch, if there is another one that `works` for
/// the game. True if it is there now.
fn renew(target : &Path, link : &str, server : &impl Server, works : impl Fn(&Path, &[u8]) -> Result<(), String>) -> Result<bool, Trouble> {
    // The player may have taken it out by now
    let Ok(old) = fs::read(target) else {
        return Ok(false);
    };
    if server.sums(link).is_some_and(|sums| sums.len() as u64 == SUMS && old.ends_with(&sums)) {
        return Ok(false);
    }
    let new = server.file(link).map_err(Trouble::Offline)?;
    if new == old {
        return Ok(false);
    }
    works(target, &new).map_err(Trouble::Unusable)?;
    replace(target, &new).map_err(|e| Trouble::Unusable(e.to_string()))?;
    Ok(true)
}

/// Only a complete file takes the place of the old one.
fn replace(target : &Path, new : &[u8]) -> std::io::Result<()> {
    let part = target.with_extension("part");
    fs::write(&part, new).and_then(|_| fs::rename(&part, target)).inspect_err(|_| _ = fs::remove_file(&part))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// Has one file or none, and counts how often somebody takes it.
    struct Shelf(Option<&'static [u8]>, Cell<u32>);

    impl Server for Shelf {
        fn sums(&self, _ : &str) -> Option<Vec<u8>> {
            self.0.map(|file| file[file.len().saturating_sub(SUMS as usize)..].to_vec())
        }

        fn file(&self, _ : &str) -> Result<Vec<u8>, String> {
            self.1.update(|count| count + 1);
            self.0.map(<[u8]>::to_vec).ok_or("offline".into())
        }
    }

    fn folder(name : &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("hd-update-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// Only BPS files with a safe link in them count.
    #[test]
    fn links_in_the_folder() {
        assert_eq!(links(Path::new("no such folder")), []);
        let folder = folder("links");
        let files = [("b.bps", "https://b.example/x.bps\n more"), ("a.BPS", "https://a.example"), ("c.bps", "<xml>https://c.example"), ("d.bps", "http://d.example"), ("e.bps", ""), ("f.txt", "https://f.example")];
        for (name, about) in files {
            // Two sizes of 0 and the length of the text; 0x80 marks the end of a number
            let start = [b"BPS1\x80\x80", &[0x80 | about.len() as u8][..], about.as_bytes()].concat();
            fs::write(folder.join(name), start).unwrap();
        }
        fs::write(folder.join("g.ips"), "PATCHEOF").unwrap();
        let expected = [("a.BPS", "https://a.example"), ("b.bps", "https://b.example/x.bps")];
        assert_eq!(links(&folder), expected.map(|(name, link)| (folder.join(name), link.to_string())));
        fs::remove_dir_all(folder).unwrap();
    }

    /// A new patch comes in, the same one is not taken again, and one that does
    /// not work or a server that is away leaves the old one as it is.
    #[test]
    fn old_patch_stays_until_there_is_a_better_one() {
        let folder = folder("renew");
        let patch = folder.join("TR.bps");
        let try_with = |shelf : &Shelf, works : bool| renew(&patch, "", shelf, |target, _| {
            assert_eq!(target, patch);
            if works { Ok(()) } else { Err("bad".into()) }
        });
        let (first, second) = (Shelf(Some(b"BPS1 one, sums sums"), Cell::new(0)), Shelf(Some(b"BPS1 two, SUMS SUMS"), Cell::new(0)));
        // A patch that was taken out does not come back
        assert_eq!(try_with(&first, true), Ok(false));
        assert!(!patch.exists());
        fs::write(&patch, "BPS1 old").unwrap();
        assert_eq!(try_with(&first, true), Ok(true));
        assert_eq!(try_with(&first, true), Ok(false));
        assert_eq!(first.1.get(), 1);
        assert_eq!(try_with(&second, false), Err(Trouble::Unusable("bad".into())));
        assert_eq!(try_with(&Shelf(None, Cell::new(0)), true), Err(Trouble::Offline("offline".into())));
        assert_eq!(fs::read(&patch).unwrap(), first.0.unwrap());
        assert_eq!(try_with(&second, true), Ok(true));
        assert_eq!(fs::read(&patch).unwrap(), second.0.unwrap());
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        fs::remove_dir_all(folder).unwrap();
    }

    /// The player hears about a new patch and about one that does not work.
    #[test]
    fn reports() {
        let text = |result| report(Path::new("x/TR.bps"), result);
        assert!(text(Ok(true)).unwrap().contains("TR was updated"));
        assert_eq!([text(Ok(false)), text(Err(Trouble::Offline(String::new())))], [None, None]);
        assert!(text(Err(Trouble::Unusable("bad".into()))).unwrap().ends_with("bad"));
    }
}
