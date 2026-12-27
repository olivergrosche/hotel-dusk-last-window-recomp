//! Tells RecompLauncher what the player has reached. It shows the achievement
//! and keeps it.
//!
//! The launcher waits at a pipe, whose name it gives to the programs that it
//! starts. One line is one message, written as JSON. Source: RecompAchievements,
//! docs/SPEC.md, "The channel".

use hd_runtime::achievements::{Message, Output};
use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::Duration;

/// How long to wait before looking for the launcher again.
const RETRY : Duration = Duration::from_secs(2);
/// How often to look for lines from the launcher.
const LISTEN : Duration = Duration::from_millis(200);

const HELLO : &str = concat!(r#"{"t":"hello","sdk":1,"console":"","memory":false,"version":""#, env!("CARGO_PKG_VERSION"), r#""}"#);

/// None if the program was not started by the launcher. The game never waits:
/// a thread of its own does the talking.
pub fn connect() -> Option<Output> {
    let pipe = std::env::var_os("RL_SESSION")?;
    let (sender, lines) = channel();
    std::thread::spawn(move || match pipe.to_str().and_then(socket) {
        Some((address, key)) => talk(&lines, || greet(TcpStream::connect(address)?, key), listen_socket),
        None => talk(&lines, || File::options().read(true).write(true).open(&pipe), listen),
    });
    // The thread only ends after the sender is gone
    Some(Box::new(move |message, frame| drop(sender.send(line(message, frame)))))
}

/// Android has no pipes for this: `tcp:<port>:<key>`, a door of the device that
/// other apps could knock on, too. Hence the key.
fn socket(session : &str) -> Option<((Ipv4Addr, u16), &str)> {
    let (port, key) = session.strip_prefix("tcp:")?.split_once(':')?;
    Some(((Ipv4Addr::LOCALHOST, port.parse().ok()?), key))
}

fn greet(mut socket : TcpStream, key : &str) -> io::Result<TcpStream> {
    send(&mut socket, key)?;
    socket.set_nonblocking(true)?;
    Ok(socket)
}

/// The same as `listen` for a socket, which can be asked without waiting.
fn listen_socket(socket : &mut TcpStream) -> io::Result<()> {
    match io::copy(socket, &mut io::sink()) {
        // Only a socket that the other side has closed comes to an end
        Ok(_) => Err(io::ErrorKind::ConnectionAborted.into()),
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(()),
        Err(error) => Err(error),
    }
}

fn line(message : Message, frame : u32) -> String {
    match message {
        Message::Event(name) => format!(r#"{{"t":"event","name":"{name}","frame":{frame}}}"#),
        Message::SaveLoaded => format!(r#"{{"t":"save_loaded","frame":{frame}}}"#),
        Message::Casual(reason) => format!(r#"{{"t":"casual","reason":"{reason}"}}"#),
    }
}

/// Sends the lines until the game ends. If the launcher is gone, they wait until
/// it is back; one that arrives twice does no harm.
fn talk<Pipe : Write>(lines : &Receiver<String>, open : impl Fn() -> io::Result<Pipe>, listen : impl Fn(&mut Pipe) -> io::Result<()>) {
    let mut waiting = VecDeque::<String>::new();
    loop {
        if let Ok(mut pipe) = open() {
            let ended = send(&mut pipe, HELLO).and_then(|()| loop {
                while let Some(line) = waiting.front() {
                    send(&mut pipe, line)?;
                    waiting.pop_front();
                }
                match lines.recv_timeout(LISTEN) {
                    Ok(line) => waiting.push_back(line),
                    Err(RecvTimeoutError::Timeout) => listen(&mut pipe)?,
                    Err(RecvTimeoutError::Disconnected) => return Ok(()),
                }
            });
            if ended.is_ok() {
                return;
            }
        }
        std::thread::sleep(RETRY);
    }
}

fn send(pipe : &mut impl Write, line : &str) -> io::Result<()> {
    pipe.write_all(format!("{line}\n").as_bytes())
}

/// Reads what the launcher wrote and forgets it: the list is only for programs
/// that check the rules on their own. If it was left in the pipe, that would
/// be full some day and the launcher would have to wait.
///
/// Reading would wait for the next line, and so would everything that is written
/// meanwhile, hence the question how much there is.
#[cfg(windows)]
fn listen(pipe : &mut File) -> io::Result<()> {
    use std::io::Read;
    use std::os::windows::io::{AsRawHandle, RawHandle};
    use std::ptr::null_mut;

    // learn.microsoft.com, "PeekNamedPipe function (namedpipeapi.h)"
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn PeekNamedPipe(pipe : RawHandle, bytes : *mut u8, size : u32, read : *mut u32, available : *mut u32, left : *mut u32) -> i32;
    }

    let mut available = 0;
    // SAFETY: the handle belongs to an open file, and everything that is not
    // wanted may be null
    if unsafe { PeekNamedPipe(pipe.as_raw_handle(), null_mut(), 0, null_mut(), &mut available, null_mut()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    io::copy(&mut pipe.take(available.into()), &mut io::sink())?;
    Ok(())
}

/// Elsewhere it is a socket, which cannot be opened like a file.
#[cfg(not(windows))]
fn listen(_ : &mut File) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    /// Writes into a text, and breaks after so many lines.
    struct Pipe {
        text : Rc<RefCell<String>>,
        lines_left : usize,
    }

    impl Write for Pipe {
        fn write(&mut self, bytes : &[u8]) -> io::Result<usize> {
            self.lines_left = self.lines_left.checked_sub(1).ok_or(io::ErrorKind::BrokenPipe)?;
            self.text.borrow_mut().push_str(std::str::from_utf8(bytes).unwrap());
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// After a new connection the launcher gets a new greeting, and the lines
    /// that it could not get before, in their order.
    #[test]
    fn nothing_is_lost() {
        let (sender, lines) = channel();
        for frame in 1..=3 {
            sender.send(line(Message::Event("jigsaw_solved"), frame)).unwrap();
        }
        drop(sender);
        let (text, opened) = (Rc::new(RefCell::new(String::new())), Cell::new(0));
        let open = || {
            opened.set(opened.get() + 1);
            Ok(Pipe { text : text.clone(), lines_left : if opened.get() == 1 { 2 } else { 9 } })
        };
        talk(&lines, open, |_| Ok(()));
        let event = |frame| line(Message::Event("jigsaw_solved"), frame);
        let expected = [HELLO.into(), event(1), HELLO.into(), event(2), event(3)];
        assert_eq!(text.borrow().lines().collect::<Vec<_>>(), expected);
    }

    /// Over a socket the key comes first, and the end of the launcher is noticed.
    #[test]
    fn over_a_socket() {
        use std::io::{BufRead, BufReader};
        let server = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let session = format!("tcp:{}:a:key", server.local_addr().unwrap().port());
        let (address, key) = socket(&session).unwrap();
        let mut client = greet(TcpStream::connect(address).unwrap(), key).unwrap();
        send(&mut client, HELLO).unwrap();
        let mut lines = BufReader::new(server.accept().unwrap().0);
        for expected in ["a:key", HELLO] {
            let mut line = String::new();
            lines.read_line(&mut line).unwrap();
            assert_eq!(line.trim_end(), expected);
        }
        assert!(listen_socket(&mut client).is_ok());
        drop(lines);
        assert!((0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(10));
            listen_socket(&mut client).is_err()
        }));
        assert_eq!(socket(r"\\.\pipe\x"), None);
    }

    /// The lines as the launcher wants them.
    #[test]
    fn format() {
        assert_eq!(line(Message::Event("story_done"), 7), r#"{"t":"event","name":"story_done","frame":7}"#);
        assert_eq!(line(Message::SaveLoaded, 8), r#"{"t":"save_loaded","frame":8}"#);
        assert_eq!(line(Message::Casual("speedhack"), 9), r#"{"t":"casual","reason":"speedhack"}"#);
    }
}
