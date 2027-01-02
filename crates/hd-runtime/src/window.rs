//! The window: both screens next to each other, the mouse as the pen (the right
//! button is a second finger) and the keyboard or a gamepad as the buttons.
//! F1 opens a menu over it.
//!
//! The console is held like a book, turned by 90 degrees: the upper screen is
//! the left page and the touch screen the right one.

use crate::controls::{Action, HINGE, Settings, THIN_GAP};
use crate::buttons::{self, Button, HAS_BUTTONS};
use crate::front::{Choice, Front, Key};
use crate::menu::{Menu, Part};
use crate::pad::{self, Button as Pad};
use crate::screen::{Place, Screen};
use crate::speaker::Control;
use hd_runtime::dialogue::Log;
use hd_runtime::gpu::Painter;
use hd_runtime::puzzle::SkipButton;
use hd_runtime::settings::GameLanguage;
use hd_runtime::{Title, language, say};
use hd_runtime::video::{FAST, HEIGHT, Input, Output, Pen, Player, Screens, Shown, WIDTH};
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{DeviceId, MouseButton, Touch, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

/// Size of a page, which is a screen on its side.
const PAGE_WIDTH : usize = HEIGHT;
const BOOK_HEIGHT : usize = WIDTH;

/// Of the line between the pages. A wider gap is black like the rest of the window.
const LINE_COLOR : u32 = 0x20_2020;

/// GBATEK, "DS Video Stuff": 59.8261 pictures per second.
const FRAME_TIME : Duration = Duration::from_nanos(16_715_113);

/// The game makes up for a delay up to this by a few faster pictures, because
/// the speakers do not wait for it. A longer one is only a pause. Less than what
/// the queue of the speakers holds: otherwise each delay would make it shorter.
const MAX_LATE : Duration = Duration::from_millis(if cfg!(target_os = "android") { 100 } else { 50 });

/// The pixel of the console at a place in the book: which screen, x and y.
/// None in the gap between the pages, which is `gap` pixels wide.
fn console_pixel(x : usize, y : usize, gap : u8) -> Option<(usize, usize, usize)> {
    let distance = PAGE_WIDTH + gap as usize;
    let (screen, across) = (x / distance, x % distance);
    (across < PAGE_WIDTH).then_some((screen, WIDTH - 1 - y, across))
}

fn book_width(gap : u8) -> usize {
    2 * PAGE_WIDTH + gap as usize
}

fn book_size(gap : u8) -> (u32, u32) {
    (book_width(gap) as u32, BOOK_HEIGHT as u32)
}

/// So many rows and columns are turned at once: going along a whole column
/// would be slow, because each of its pixels is far from the last one in memory.
const BLOCK : usize = 16;

/// Both screens as the two pages of a book.
fn book(screens : &Screens, gap : u8) -> Vec<Shown> {
    let mut picture = Vec::new();
    turn(screens, gap, &mut picture);
    picture
}

/// The same into a picture that is there already, which saves the time to get
/// new memory.
fn turn(screens : &Screens, gap : u8, picture : &mut Vec<Shown>) {
    let width = book_width(gap);
    if picture.len() != width * BOOK_HEIGHT {
        picture.clear();
    }
    let between = Shown { color : if gap <= THIN_GAP { LINE_COLOR } else { 0 }, ..Shown::default() };
    picture.resize(width * BOOK_HEIGHT, between);
    for (screen, pixels) in screens.iter().enumerate() {
        let left = screen * (PAGE_WIDTH + gap as usize);
        for (top, start) in (0..BOOK_HEIGHT).step_by(BLOCK).flat_map(|top| (0..PAGE_WIDTH).step_by(BLOCK).map(move |start| (top, start))) {
            for y in top..top + BLOCK {
                let row = &mut picture[y * width + left + start..][..BLOCK];
                // As `console_pixel` says
                let column = pixels[start * WIDTH + WIDTH - 1 - y..].iter().step_by(WIDTH);
                row.iter_mut().zip(column).for_each(|(turned, pixel)| *turned = *pixel);
            }
        }
    }
}

/// What the pen does if the mouse button is pressed at this place.
fn pen(x : f32, y : f32, gap : u8) -> Pen {
    let inside = (0.0..book_width(gap) as f32).contains(&x) && (0.0..BOOK_HEIGHT as f32).contains(&y);
    let (screen, x, y) = inside.then(|| console_pixel(x as usize, y as usize, gap))??;
    (screen == 1).then_some((x as u8, y as u8))
}

/// What presses on the touch screen.
#[derive(Clone, Copy, PartialEq)]
enum Finger {
    /// The left mouse button, which follows the mouse.
    Mouse,
    /// The right mouse button stays where it was pressed: a second finger,
    /// for the switches that have to be pushed together.
    Pinned,
    /// The same two for keys and the gamepad.
    KeyMouse,
    KeyPinned,
    /// A finger on the monitor.
    Touch(u64),
}

/// The screen of the console feels only one place. With several fingers on it
/// that is the one in the middle between them.
fn middle(fingers : impl Iterator<Item = (u8, u8)>) -> Pen {
    let (x, y, count) = fingers.fold((0, 0, 0), |(x, y, n), at| (x + at.0 as u32, y + at.1 as u32, n + 1));
    (count > 0).then(|| ((x / count) as u8, (y / count) as u8))
}

/// A finger on the left page that walks: it pulls Kyle like a stick that is where the
/// finger came down. A short tap there still goes on with a text, see `tap.rs`.
struct Walk {
    finger : Finger,
    /// The middle of the stick, in pixels of the book.
    start : (f32, f32),
    /// It has left the middle, and is no tap any more.
    moves : bool,
}

/// How far the finger has to go before he walks, and how far the middle of the stick is
/// behind it at most: so he turns back at once, wherever the finger is by then.
const STICK_REST : f32 = 10.0;
const STICK_LENGTH : f32 = 40.0;

/// Two directions count from here on, as a part of the whole way: eight equal parts.
const STICK_BOTH : f32 = 0.383;

/// The D-pad, with which the games let him walk and turn.
const WALK : [Action; 4] = [Action::Button(1 << 4), Action::Button(1 << 5), Action::Button(1 << 6), Action::Button(1 << 7)];

impl Walk {
    /// None for a finger that comes down somewhere else.
    fn begin(finger : Finger, start : (f32, f32)) -> Option<Walk> {
        let is_left = (0.0..PAGE_WIDTH as f32).contains(&start.0) && (0.0..BOOK_HEIGHT as f32).contains(&start.1);
        is_left.then_some(Walk { finger, start, moves : false })
    }

    /// The finger is here now. Returns what it holds.
    fn pull(&mut self, at : (f32, f32)) -> Vec<Action> {
        let (x, y) = (at.0 - self.start.0, at.1 - self.start.1);
        let far = x.hypot(y);
        if far < STICK_REST {
            return Vec::new();
        }
        self.moves = true;
        let behind = (1.0 - STICK_LENGTH / far).max(0.0);
        self.start = (self.start.0 + x * behind, self.start.1 + y * behind);
        WALK.into_iter().zip([-y, y, -x, x]).filter(|(_, part)| *part > far * STICK_BOTH).map(|(action, _)| action).collect()
    }
}

/// Opens and closes the menu.
const MENU : KeyCode = KeyCode::F1;
/// Switches between a window and the whole monitor. Alt and Enter do the same.
const FULL : KeyCode = KeyCode::F11;
/// Together they do the same as `MENU`.
const PAD_MENU : [Pad; 2] = [Pad::Start, Pad::Select];

/// So long the first page does not listen to the gamepad when it has just come.
const SETTLING : Duration = Duration::from_millis(400);

/// How far the stick moves the pen in a second, in pixels of the book.
const PEN_SPEED : f32 = 260.0;

/// Shared by the window and the game, which run in threads of their own.
struct Shared {
    /// A finished picture that is not in the window yet.
    screens : Option<Screens>,
    /// An old one, whose memory can be used again.
    spare : Option<Screens>,
    input : Input,
    /// The game stands still.
    paused : bool,
}

/// With what wakes the game when it may go on.
type Link = Arc<(Mutex<Shared>, Condvar)>;

/// What the other threads tell the window.
enum Event {
    /// The game has a new picture.
    Picture,
    /// The player did something with the gamepad.
    Pad(pad::State),
    /// A finger on the screen of a phone.
    Touch(Touch),
    /// The button "back" of a phone.
    Back,
    /// The first page is in front again, or a file for it is there.
    Look,
    Ended,
}

/// Where the functions below send what they get.
static WINDOW : OnceLock<EventLoopProxy<Event>> = OnceLock::new();

/// Tells the window about a finger that Android has seen.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn touch(id : u64, phase : TouchPhase, (x, y) : (f32, f32)) {
    let touch = Touch { device_id : DeviceId::dummy(), phase, location : PhysicalPosition::new(x, y).cast(), force : None, id };
    WINDOW.get().into_iter().for_each(|window| _ = window.send_event(Event::Touch(touch)));
}

/// Tells the window about a new picture. Only now, because the graphics card
/// does one thing after the other: the game would have to wait for the window.
pub fn scene_started() {
    WINDOW.get().into_iter().for_each(|window| _ = window.send_event(Event::Picture));
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn back() {
    WINDOW.get().into_iter().for_each(|window| _ = window.send_event(Event::Back));
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn look() {
    WINDOW.get().into_iter().for_each(|window| _ = window.send_event(Event::Look));
}

/// Tells the window that the game has ended, also if it ends with a panic.
struct End(EventLoopProxy<Event>);

impl Drop for End {
    fn drop(&mut self) {
        let _ = self.0.send_event(Event::Ended);
    }
}

/// Opens the window and runs `game` with the output for its pictures, what the
/// player does and the painter for its 3D scenes. Ends the program when the window is closed. The
/// settings of the player are in the file `path`; the speakers follow `control`,
/// and the menu presses `skip` and shows the `log`. Without a `rom` the first page
/// asks which game to play.
pub fn run(
    rom : Option<(Title, PathBuf)>,
    path : PathBuf,
    control : Arc<Control>,
    skip : Arc<SkipButton>,
    log : Log,
    game : impl FnOnce(PathBuf, GameLanguage, Output, Player, Painter) -> Result<(), String> + Send + 'static,
) -> Result<(), String> {
    let mut events = EventLoop::with_user_event();
    #[cfg(target_os = "android")]
    winit::platform::android::EventLoopBuilderExtAndroid::with_android_app(&mut events, crate::android::app());
    let events = events.build().map_err(|e| e.to_string())?;
    let _ = WINDOW.set(events.create_proxy());
    let shared = Link::new((Mutex::new(Shared { screens : None, spare : None, input : Input::default(), paused : false }), Condvar::new()));
    let (proxy, end) = (events.create_proxy(), End(events.create_proxy()));
    let output = output(shared.clone(), move || {
        let _ = proxy.send_event(Event::Picture);
    });
    let player = player(shared.clone());
    let pads = events.create_proxy();
    pad::watch(move |state| pads.send_event(Event::Pad(state)).is_ok());
    let start = move |rom, language, painter| {
        std::thread::spawn(move || {
            let _end = end;
            #[cfg(target_os = "android")]
            crate::android::hurry();
            game(rom, language, output, player, painter)
        })
    };

    let mut settings = Settings::open(&path);
    language::set(settings.menu);
    // RecompLauncher says so when the player sits in front of a television
    settings.full |= std::env::var("RECOMPLAUNCHER_MODE").is_ok_and(|mode| mode == "bigpicture");
    let (title, rom) = rom.map_or((None, None), |(title, rom)| (Some(title), Some(rom)));
    let mut book = Book {
        front : title.is_none().then(|| Front::new(None)),
        since : Instant::now(),
        title : title.unwrap_or_default(),
        rom,
        painter : None,
        shared,
        settings,
        path,
        control,
        skip,
        log,
        start : Some(Box::new(start)),
        game : None,
        open : None,
        screens : None,
        picture : Vec::new(),
        mouse : None,
        fingers : Vec::new(),
        walk : None,
        pushed : Vec::new(),
        is_fast : false,
        keys : Vec::new(),
        pads : Vec::new(),
        stale : Vec::new(),
        result : Ok(()),
        is_dark : true,
        ended : false,
    };
    events.run_app(&mut book).map_err(|e| e.to_string())?;
    book.result?;
    if let Some(game) = book.game.filter(|_| book.ended) {
        return game.join().unwrap_or_else(|_| Err(say!("oyun durdu", "the game has crashed" | "das Spiel ist abgestürzt")));
    }
    std::process::exit(0) // the game never ends by itself
}

type Game = JoinHandle<Result<(), String>>;

/// The window and what the player does in it.
struct Book {
    /// The first page, until the game has its first picture.
    front : Option<Front>,
    /// Since when the first page is in front.
    since : Instant,
    title : Title,
    shared : Link,
    settings : Settings,
    /// The file of the settings.
    path : PathBuf,
    control : Arc<Control>,
    skip : Arc<SkipButton>,
    log : Log,
    /// Starts the game, as soon as the window is open.
    start : Option<Box<dyn FnOnce(PathBuf, GameLanguage, Painter) -> Game>>,
    /// What it needs.
    rom : Option<PathBuf>,
    painter : Option<Painter>,
    game : Option<Game>,
    open : Option<(Arc<Window>, Screen, Menu)>,
    /// The last picture, for when the gap changes while the game stands still.
    screens : Option<Screens>,
    /// The two pages of it.
    picture : Vec<Shown>,
    /// In pixels of the window.
    mouse : Option<PhysicalPosition<f64>>,
    /// Where they press, in pixels of the window.
    fingers : Vec<(Finger, PhysicalPosition<f64>)>,
    walk : Option<Walk>,
    /// The fingers that hold a button on the screen. They are not pens.
    pushed : Vec<(u64, Button)>,
    /// The switch on the screen is on.
    is_fast : bool,
    /// The keys that are held.
    keys : Vec<KeyCode>,
    /// The same for the gamepad.
    pads : Vec<Pad>,
    /// Buttons that were pressed for the menu and do nothing in the game until
    /// they go up.
    stale : Vec<Pad>,
    result : Result<(), String>,
    /// The game has not shown a picture yet. Its first start takes a while.
    is_dark : bool,
    ended : bool,
}

impl ApplicationHandler<Event> for Book {
    /// Comes when the program may open windows: once on a PC, and on a phone
    /// whenever the player comes back.
    fn resumed(&mut self, events : &ActiveEventLoop) {
        if let Some((window, screen, _)) = &mut self.open {
            if let Err(error) = screen.attach(window.clone()) {
                self.result = Err(error);
                events.exit();
            }
            self.rest(false);
            self.look();
            return;
        }
        match open(events, self.front.is_none().then_some(self.title), self.settings.gap) {
            Ok((window, mut screen, painter)) => {
                apply(&self.settings, &window, &mut screen, &self.control);
                let mut menu = Menu::new(&window, self.title, self.settings.game, self.skip.clone(), self.log.clone());
                menu.is_front = self.front.is_some();
                self.open = Some((window, screen, menu));
                self.painter = Some(painter);
                self.since = Instant::now();
                self.begin();
                self.open.iter().for_each(|(window, ..)| window.request_redraw());
            }
            Err(error) => {
                self.result = Err(say!("pencere açılamadı: {error}", "the window could not be opened: {error}" | "das Fenster ließ sich nicht öffnen: {error}"));
                events.exit();
            }
        }
    }

    /// Only phones say so: there is no window anymore until `resumed`.
    fn suspended(&mut self, _ : &ActiveEventLoop) {
        self.open.iter_mut().for_each(|(_, screen, _)| screen.detach());
        self.rest(true);
    }

    fn user_event(&mut self, events : &ActiveEventLoop, event : Event) {
        match event {
            Event::Picture => self.open.iter().for_each(|(window, ..)| window.request_redraw()),
            Event::Pad(state) => {
                let Some((window, _, menu)) = &self.open else { return };
                // Another program may be in front
                let has_focus = window.has_focus();
                let (was_open, old) = (menu.is_open, self.settings.clone());
                if has_focus && state.motion != [0.0; 2] {
                    self.steer(state.motion);
                }
                if self.front.is_some() {
                    return self.front_pad(events, if has_focus { state.held } else { Vec::new() }, old);
                }
                self.pad(if has_focus { state.held } else { Vec::new() });
                self.settle(was_open, old);
                self.quit(events);
            }
            Event::Touch(touch) => {
                let Some((window, ..)) = &self.open else { return };
                self.window_event(events, window.id(), WindowEvent::Touch(touch));
            }
            Event::Back => {
                let Some((.., menu)) = &mut self.open else { return };
                let (was_open, old) = (menu.is_open, self.settings.clone());
                if let Some(front) = &mut self.front {
                    if was_open {
                        menu.set_open(false);
                    } else if !front.back() && front.starts.is_none() {
                        self.choose(events, Choice::Quit);
                    }
                    self.open.iter().for_each(|(window, ..)| window.request_redraw());
                    return;
                }
                menu.set_open(!was_open);
                self.settle(was_open, old);
            }
            Event::Look => self.look(),
            Event::Ended => {
                self.ended = true;
                events.exit();
            }
        }
    }

    fn window_event(&mut self, events : &ActiveEventLoop, _ : WindowId, event : WindowEvent) {
        let Some((window, _, menu)) = &mut self.open else { return };
        let (was_open, old) = (menu.is_open, self.settings.clone());
        let is_for_menu = menu.takes_key();
        let is_covered = was_open || self.front.as_ref().is_some_and(Front::has_sheet);
        // The first page has its own way for the keys
        if self.front.is_none() || is_covered || !matches!(event, WindowEvent::KeyboardInput { .. }) {
            menu.event(window, &event, &mut self.settings);
        }
        if self.front.is_some() && self.front_event(events, &event, was_open) {
            self.follow_front(events, old);
            return;
        }
        let Some((window, screen, menu)) = &mut self.open else { return };
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::Resized(size) => {
                screen.resize(size.width, size.height);
                window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                // Turning the pages takes a while; the game does not wait for it
                let screens = self.shared.0.lock().unwrap().screens.take();
                if let Some(screens) = screens {
                    turn(&screens, self.settings.gap, &mut self.picture);
                    screen.load(&self.picture);
                    if let Some(old) = self.screens.replace(screens) {
                        self.shared.0.lock().unwrap().spare = Some(old);
                    }
                    self.is_dark = false;
                    if self.front.take().is_some() {
                        menu.leave_front();
                        self.stale.clone_from(&self.pads);
                    }
                }
                let drawing = match menu.is_open {
                    _ if let Some(front) = &mut self.front => Some(menu.draw_front(window, front, &mut self.settings)),
                    true => Some(menu.draw(window, &mut self.settings)),
                    false if self.is_dark => Some(menu.note(window, &say!("Oyun hazırlanıyor...", "Getting the game ready..." | "Das Spiel wird vorbereitet …"))),
                    false if HAS_BUTTONS => {
                        let size = window.inner_size();
                        let pushed = self.pushed.iter().map(|(_, button)| *button).filter(|button| *button != Button::Fast);
                        let pushed : Vec<_> = pushed.chain(self.is_fast.then_some(Button::Fast)).collect();
                        Some(menu.buttons(window, &buttons::spots(self.title, (size.width, size.height), screen.place()), &pushed))
                    }
                    false => menu.hint(window)
                };
                if let Err(error) = screen.show(drawing) {
                    self.result = Err(error);
                    events.exit();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                // The stick moves the mouse by parts of a pixel, which are
                // missing in this answer to it
                let is_answer = |at : PhysicalPosition<f64>| (at.x - position.x).abs() < 1.0 && (at.y - position.y).abs() < 1.0;
                if !self.mouse.is_some_and(is_answer) {
                    self.mouse = Some(position);
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let finger = match button {
                    MouseButton::Left => Finger::Mouse,
                    MouseButton::Right => Finger::Pinned,
                    _ => return,
                };
                let at = self.mouse.filter(|_| state.is_pressed());
                if finger == Finger::Mouse && let Some(at) = at {
                    self.walk = Walk::begin(finger, in_book(at, screen.place()));
                }
                press(&mut self.fingers, finger, at);
            }
            WindowEvent::Touch(touch) => {
                menu.pointer = None;
                let down = matches!(touch.phase, TouchPhase::Started | TouchPhase::Moved);
                if HAS_BUTTONS && !was_open && touch.phase == TouchPhase::Started {
                    let size = window.inner_size();
                    let spots = buttons::spots(self.title, (size.width, size.height), screen.place());
                    match buttons::at(&spots, touch.location.cast::<f32>().into()) {
                        Some(Button::Menu) => menu.set_open(true),
                        Some(Button::Log) => menu.toggle_log(),
                        Some(button) => {
                            self.is_fast ^= button == Button::Fast;
                            self.pushed.push((touch.id, button));
                        }
                        None => {}
                    }
                }
                if !down {
                    self.pushed.retain(|(id, _)| *id != touch.id);
                }
                let down = down && !self.pushed.iter().any(|(id, _)| *id == touch.id);
                if down && touch.phase == TouchPhase::Started && self.walk.is_none() {
                    self.walk = Walk::begin(Finger::Touch(touch.id), in_book(touch.location, screen.place()));
                }
                press(&mut self.fingers, Finger::Touch(touch.id), down.then_some(touch.location));
            }
            WindowEvent::KeyboardInput { event : key, .. } => {
                let PhysicalKey::Code(code) = key.physical_key else { return };
                if !key.repeat {
                    let fills = key_changed(&mut self.keys, code, key.state.is_pressed());
                    self.settings.full ^= fills;
                    if code == MENU && key.state.is_pressed() {
                        menu.set_open(!menu.is_open);
                    }
                    if key.state.is_pressed() && !is_for_menu && matches!(self.settings.action(code), Some(Action::Log)) {
                        menu.toggle_log();
                    }
                }
            }
            WindowEvent::Focused(true) => self.open.iter().for_each(|(_, screen, _)| screen.come_back()),
            // Other windows get to know when the keys go up
            WindowEvent::Focused(false) => {
                self.fingers.clear();
                self.keys.clear();
                self.pads.clear();
            }
            _ => {}
        }
        if self.front.is_some() {
            return self.follow_front(events, old);
        }
        self.settle(was_open, old);
        self.quit(events);
    }
}

impl Book {
    /// The game stands still while nobody can see it, and so does the sound.
    fn rest(&mut self, rests : bool) {
        self.pushed.clear();
        self.fingers.clear();
        let is_open = self.open.as_ref().is_some_and(|(.., menu)| menu.is_open);
        self.shared.0.lock().unwrap().paused = rests || is_open;
        self.shared.1.notify_one();
        if !rests {
            self.open.iter().for_each(|(window, ..)| window.request_redraw());
        }
    }

    /// Moves the mouse like the stick of the gamepad says, inside of the window.
    fn steer(&mut self, motion : [f32; 2]) {
        let Some((window, screen, menu)) = &mut self.open else { return };
        let (place, size) = (screen.place(), window.inner_size());
        // It begins in the middle of the page that feels the pen
        let start = (PAGE_WIDTH as f32 * 1.5 + self.settings.gap as f32, BOOK_HEIGHT as f32 / 2.0);
        let start = PhysicalPosition::new(place.left + start.0 * place.scale, place.top + start.1 * place.scale).cast();
        let at = steered(self.mouse.unwrap_or(start), motion.map(|part| part * PEN_SPEED * place.scale), size);
        self.mouse = Some(at);
        // Without this the pen still works, but nobody sees where it is
        let _ = window.set_cursor_position(at);
        // Phones have no mouse that could be moved
        if HAS_BUTTONS {
            menu.pointer = Some(at);
            window.request_redraw();
        }
    }

    /// These buttons of the gamepad are held now.
    fn pad(&mut self, held : Vec<Pad>) {
        let Some((window, _, menu)) = &mut self.open else { return };
        let is_new = |pad : &Pad| !self.pads.contains(pad);
        for pad in held.iter().copied().filter(is_new) {
            if menu.is_open && menu.pad(pad, &mut self.settings) {
                continue;
            }
            if PAD_MENU.contains(&pad) && PAD_MENU.iter().all(|pad| held.contains(pad)) || menu.is_open && pad == Pad::East {
                menu.set_open(!menu.is_open);
            } else if matches!(self.settings.pad_action(pad), Some(Action::Log)) {
                menu.toggle_log();
            }
        }
        let clicks = |pads : &[Pad]| pads.contains(&Pad::South);
        if menu.is_open && clicks(&held) != clicks(&self.pads) && let Some(mouse) = self.mouse {
            menu.click(window, mouse, clicks(&held));
        }
        self.stale.retain(|pad| held.contains(pad));
        self.pads = held;
    }

    fn quit(&mut self, events : &ActiveEventLoop) {
        let Some((.., menu)) = &mut self.open else { return };
        let next = if menu.changes_game() { Some(Some(self.title.other())) } else { menu.leaves().then_some(None) };
        if let Some(Err(error)) = next.map(crate::player::start) {
            menu.set_error(Some(error));
            return;
        }
        if menu.quits() {
            events.exit();
        }
    }

    /// Starts the game, if it is known which one and the window is there.
    fn begin(&mut self) {
        let Some(rom) = self.rom.take_if(|_| self.painter.is_some()) else { return };
        let (Some(start), Some(painter), Some((window, _, menu))) = (self.start.take(), self.painter.take(), &mut self.open) else { return };
        menu.begin(self.title, self.settings.game);
        window.set_title(self.title.name());
        self.game = Some(start(rom, self.settings.game, painter));
    }

    /// The first page is in front again: the game has ended, or a file has come.
    fn look(&mut self) {
        let Some(front) = &mut self.front else { return };
        #[cfg(target_os = "android")]
        {
            // The game had the same settings
            self.settings = Settings::open(&self.path);
            language::set(self.settings.menu);
            front.starts = None;
            front.message = crate::player::message().or(front.message.take());
        }
        front.look();
        self.since = Instant::now();
        self.open.iter().for_each(|(window, ..)| window.request_redraw());
    }

    /// What an event does on the first page. False if it does the same as in the game.
    fn front_event(&mut self, events : &ActiveEventLoop, event : &WindowEvent, was_open : bool) -> bool {
        let (Some((window, _, menu)), Some(front)) = (&mut self.open, &mut self.front) else { return false };
        match event {
            WindowEvent::RedrawRequested => {
                // Only the picture of the game comes from there
                return false;
            }
            WindowEvent::KeyboardInput { event : key, is_synthetic, .. } => {
                let PhysicalKey::Code(code) = key.physical_key else { return true };
                if *is_synthetic || key.repeat {
                    return true;
                }
                let is_down = key.state.is_pressed();
                if key_changed(&mut self.keys, code, is_down) {
                    self.settings.full ^= true;
                } else if is_down && !was_open {
                    match code {
                        KeyCode::Escape => _ = front.back(),
                        KeyCode::ArrowUp | KeyCode::KeyW => front.key(Key::Up),
                        KeyCode::ArrowDown | KeyCode::KeyS => front.key(Key::Down),
                        KeyCode::ArrowLeft | KeyCode::KeyA => front.key(Key::Left),
                        KeyCode::ArrowRight | KeyCode::KeyD => front.key(Key::Right),
                        KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => front.key(Key::Accept),
                        _ => {}
                    }
                }
                window.request_redraw();
            }
            WindowEvent::CursorMoved { position, .. } => self.mouse = Some(*position),
            WindowEvent::Touch(_) => menu.pointer = None,
            WindowEvent::Focused(false) => {
                self.keys.clear();
                self.pads.clear();
                self.since = Instant::now();
            }
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::MouseInput { .. } => {}
            _ => return false,
        }
        true
    }

    /// These buttons of the gamepad are held now, on the first page.
    fn front_pad(&mut self, events : &ActiveEventLoop, held : Vec<Pad>, old : Settings) {
        let (Some((window, _, menu)), Some(front)) = (&mut self.open, &mut self.front) else { return };
        // A button that was still held from before must not start a game
        let is_ready = self.since.elapsed() > SETTLING;
        let new : Vec<Pad> = held.iter().copied().filter(|pad| is_ready && !self.pads.contains(pad)).collect();
        let is_covered = menu.is_open || front.has_sheet();
        for pad in new {
            if menu.is_open && menu.pad(pad, &mut self.settings) {
                continue;
            }
            let key = match pad {
                Pad::DPadUp => Some((Key::Up, egui::Key::ArrowUp)),
                Pad::DPadDown => Some((Key::Down, egui::Key::ArrowDown)),
                Pad::DPadLeft => Some((Key::Left, egui::Key::ArrowLeft)),
                Pad::DPadRight => Some((Key::Right, egui::Key::ArrowRight)),
                Pad::South => Some((Key::Accept, egui::Key::Enter)),
                _ => None,
            };
            match (key, pad) {
                (Some((Key::Accept, _)), _) if is_covered && menu.pointer.is_some() => {}
                (Some((key, egui_key)), _) => {
                    if key != Key::Accept {
                        menu.pointer = None;
                    }
                    if is_covered { menu.walk(window, egui_key) } else { front.key(key) }
                }
                (None, Pad::East) if menu.is_open => menu.set_open(false),
                (None, Pad::East) => _ = front.back(),
                _ => {}
            }
        }
        let clicks = |pads : &[Pad]| pads.contains(&Pad::South);
        if is_covered && is_ready && clicks(&held) != clicks(&self.pads) && let Some(pointer) = menu.pointer {
            menu.click(window, pointer, clicks(&held));
        }
        self.pads = held;
        window.request_redraw();
        self.follow_front(events, old);
    }

    /// After every event on the first page: does what the player has chosen there.
    fn follow_front(&mut self, events : &ActiveEventLoop, old : Settings) {
        let (Some((window, screen, menu)), Some(front)) = (&mut self.open, &mut self.front) else { return };
        if self.settings != old {
            language::set(self.settings.menu);
            apply(&self.settings, window, screen, &self.control);
            menu.set_error(self.settings.save(&self.path).err());
            if self.settings.gap != old.gap {
                screen.resize_picture(book_size(self.settings.gap));
            }
            window.request_redraw();
        }
        if let Some(choice) = front.choice() {
            self.choose(events, choice);
        }
    }

    fn choose(&mut self, events : &ActiveEventLoop, choice : Choice) {
        let (Some((window, _, menu)), Some(front)) = (&mut self.open, &mut self.front) else { return };
        window.request_redraw();
        match choice {
            Choice::Play(title) => {
                front.starts = Some(title);
                menu.pointer = None;
                #[cfg(target_os = "android")]
                crate::player::play(title);
                #[cfg(not(target_os = "android"))]
                if let Some(rom) = crate::player::rom(title) {
                    crate::player::plays(&rom);
                    (self.title, self.rom) = (title, Some(rom));
                    self.begin();
                }
            }
            Choice::Settings => menu.open_part(Part::Settings),
            Choice::Controls => menu.open_part(Part::Controls),
            Choice::Files(wish) => {
                front.message = crate::player::fulfil(wish, window);
                front.look();
                // The dialog has seen the keys go up
                self.keys.clear();
                self.since = Instant::now();
            }
            Choice::Folder => front.message = crate::player::open_folder().err(),
            #[cfg(target_os = "android")]
            Choice::Quit => crate::player::quit(),
            #[cfg(not(target_os = "android"))]
            Choice::Quit => events.exit(),
        }
        #[cfg(target_os = "android")]
        let _ = events;
    }

    /// After every event: follows the settings if they are not the `old` ones
    /// any more, and tells the game what the player does.
    fn settle(&mut self, was_open : bool, old : Settings) {
        let Some((window, screen, menu)) = &mut self.open else { return };
        if self.settings != old {
            language::set(self.settings.menu);
            apply(&self.settings, window, screen, &self.control);
            menu.set_error(self.settings.save(&self.path).err());
        }
        if self.settings.gap != old.gap {
            screen.resize_picture(book_size(self.settings.gap));
        }
        if self.settings != old && let Some(screens) = &self.screens {
            // The window may need other parts of it now
            turn(screens, self.settings.gap, &mut self.picture);
            screen.load(&self.picture);
        }
        // Nothing that was pressed for the menu may reach the game
        if menu.is_open || was_open {
            self.fingers.clear();
            self.pushed.clear();
            self.keys.clear();
            self.stale.clone_from(&self.pads);
        }
        if menu.is_open != was_open || self.settings != old {
            window.request_redraw();
        }
        let pads : Vec<Pad> = self.pads.iter().copied().filter(|pad| !self.stale.contains(pad)).collect();
        let mut held = held(&self.settings, &self.keys, &pads);
        held.extend(self.pushed.iter().filter_map(|(_, button)| button.action()));
        held.extend(self.is_fast.then_some(Action::Fast));
        self.mouse.into_iter().for_each(|mouse| follow(&mut self.fingers, &held, mouse));
        let place = screen.place();
        let walking = self.walk.as_ref().and_then(|walk| self.fingers.iter().find(|(finger, _)| *finger == walk.finger)).map(|(_, at)| in_book(*at, place));
        match (&mut self.walk, walking) {
            (Some(walk), Some(at)) => held.extend(walk.pull(at)),
            // It was lifted
            _ => self.walk = None,
        }
        // It may slide onto the other page, and does not press there
        let walker = self.walk.as_ref().filter(|walk| walk.moves).map(|walk| walk.finger);
        let others = || self.fingers.iter().filter(|(finger, _)| Some(*finger) != walker);
        let pen = middle(others().filter_map(|(_, at)| {
            let (x, y) = in_book(*at, place);
            pen(x, y, self.settings.gap)
        }));
        let touched = others().next().is_some();
        let mut shared = self.shared.0.lock().unwrap();
        shared.input = Input { pen, touched, instant : self.settings.instant, no_lobby : !self.settings.lobby, ..input(&held) };
        shared.paused = menu.is_open;
        self.control.fast.store(shared.input.fast, Relaxed);
        self.shared.1.notify_one();
    }
}

/// Does what the settings say, apart from the controls.
fn apply(settings : &Settings, window : &Window, screen : &mut Screen, control : &Control) {
    screen.set_size(settings.size as f32 / 100.0, settings.covers);
    screen.set_smooth(settings.soft, settings.sharp, settings.text);
    control.volume.store(settings.volume, Relaxed);
    pad::RUMBLES.store(settings.rumble, Relaxed);
    if window.fullscreen().is_some() != settings.full {
        // On the monitor where the window is
        window.set_fullscreen(settings.full.then_some(Fullscreen::Borderless(None)));
    }
}

/// Keeps the keys that are held. Returns whether this one switches between a
/// window and the whole monitor; then it does nothing in the game, where Enter
/// is a button.
fn key_changed(keys : &mut Vec<KeyCode>, code : KeyCode, is_down : bool) -> bool {
    let has_alt = keys.iter().any(|key| matches!(key, KeyCode::AltLeft | KeyCode::AltRight));
    let fills = is_down && (code == FULL || has_alt && matches!(code, KeyCode::Enter | KeyCode::NumpadEnter));
    keys.retain(|held| *held != code);
    if is_down && !fills {
        keys.push(code);
    }
    fills
}

/// What the held keys and buttons do.
fn held(settings : &Settings, keys : &[KeyCode], pads : &[Pad]) -> Vec<Action> {
    let keys = keys.iter().filter_map(|key| settings.action(*key));
    keys.chain(pads.iter().filter_map(|pad| settings.pad_action(*pad))).collect()
}

/// What the game gets of that, without the pen.
fn input(held : &[Action]) -> Input {
    let mut input = Input::default();
    for action in held {
        match action {
            Action::Button(button) => input.buttons |= button,
            Action::Lid => input.lid_closed = true,
            Action::Blow => input.blowing = true,
            Action::Fast => input.fast = true,
            Action::Press | Action::Pin | Action::Log => {}
        }
    }
    input
}

/// Moves the fingers that go where the mouse goes, and presses or lifts those
/// that belong to keys and buttons.
fn follow(fingers : &mut Vec<(Finger, PhysicalPosition<f64>)>, held : &[Action], mouse : PhysicalPosition<f64>) {
    fingers.iter_mut().filter(|(finger, _)| *finger == Finger::Mouse).for_each(|(_, at)| *at = mouse);
    press(fingers, Finger::KeyMouse, held.iter().any(|action| matches!(action, Action::Press)).then_some(mouse));
    let pinned = fingers.iter().find(|(finger, _)| *finger == Finger::KeyPinned).map_or(mouse, |(_, at)| *at);
    press(fingers, Finger::KeyPinned, held.iter().any(|action| matches!(action, Action::Pin)).then_some(pinned));
}

/// Where something in the window is after it was moved. It stays inside.
fn steered(at : PhysicalPosition<f64>, [x, y] : [f32; 2], size : PhysicalSize<u32>) -> PhysicalPosition<f64> {
    let inside = |at : f64, by : f32, size : u32| (at + by as f64).clamp(0.0, size.saturating_sub(1) as f64);
    PhysicalPosition::new(inside(at.x, x, size.width), inside(at.y, y, size.height))
}

/// Puts a finger down or moves it. Without a place it is lifted.
fn press(fingers : &mut Vec<(Finger, PhysicalPosition<f64>)>, finger : Finger, at : Option<PhysicalPosition<f64>>) {
    fingers.retain(|(other, _)| *other != finger);
    fingers.extend(at.map(|at| (finger, at)));
}

/// Opens the window in the middle of the monitor, as large as four fifths of
/// it. The pages are `gap` pixels apart.
fn open(events : &ActiveEventLoop, title : Option<Title>, gap : u8) -> Result<(Arc<Window>, Screen, Painter), String> {
    let (book, widest) = (book_size(gap), book_size(HINGE));
    if cfg!(target_os = "android") {
        // The app has one window, as large as the screen
        let window = Arc::new(events.create_window(Window::default_attributes()).map_err(|e| e.to_string())?);
        let (mut screen, painter) = Screen::new(window.clone(), book)?;
        screen.show(None)?;
        return Ok((window, screen, painter));
    }
    let monitor = events.primary_monitor().or_else(|| events.available_monitors().next()).ok_or("monitör yok")?;
    let room = monitor.size();
    let scale = crate::screen::place(book, (room.width * 4 / 5, room.height * 4 / 5), 0.0, 1.0).scale.max(1.0);
    let size = PhysicalSize::new(book.0 as f32 * scale, book.1 as f32 * scale);
    let options = Window::default_attributes()
        .with_title(title.map_or("Hotel Dusk / Last Window", Title::name))
        .with_inner_size(size)
        .with_min_inner_size(PhysicalSize::new(widest.0, widest.1))
        .with_visible(false);
    let window = Arc::new(events.create_window(options).map_err(|e| e.to_string())?);
    let middle = |start : i32, room : u32, size : u32| start + (room as i32 - size as i32) / 2;
    let (corner, size) = (monitor.position(), window.outer_size());
    window.set_outer_position(PhysicalPosition::new(
        middle(corner.x, room.width, size.width),
        middle(corner.y, room.height, size.height),
    ));
    let (mut screen, painter) = Screen::new(window.clone(), book)?;
    // Black until the first picture is there
    screen.show(None)?;
    window.set_visible(true);
    Ok((window, screen, painter))
}

/// The place in the book for one in the window.
fn in_book(at : PhysicalPosition<f64>, place : Place) -> (f32, f32) {
    ((at.x as f32 - place.left) / place.scale, (at.y as f32 - place.top) / place.scale)
}

/// Holds the game back to the speed of the console, or completely while the menu
/// is open, and says what the player does.
fn player(shared : Link) -> Player {
    let mut next = Instant::now();
    #[cfg(target_os = "android")]
    let mut begin = Instant::now();
    Box::new(move || {
        #[cfg(target_os = "android")]
        crate::android::worked(begin.elapsed(), FRAME_TIME * 3 / 4);
        let is_fast = shared.0.lock().unwrap().input.fast;
        next += if is_fast { FRAME_TIME / FAST } else { FRAME_TIME };
        let now = Instant::now();
        let late = now > next + FRAME_TIME;
        if now > next + MAX_LATE {
            next = now;
        }
        std::thread::sleep(next.saturating_duration_since(now));
        let (shared, wake) = &*shared;
        let input = wake.wait_while(shared.lock().unwrap(), |shared| shared.paused).unwrap().input;
        #[cfg(target_os = "android")]
        (begin = Instant::now());
        Input { late, ..input }
    })
}

/// Hands pictures to the window. While the menu is open the game stands still,
/// and nothing but `tell` lets the window know about the last one.
fn output(shared : Link, tell : impl Fn() + Send + 'static) -> Output {
    Box::new(move |screens| {
        // Perhaps the window has not even seen the last one
        let spare = {
            let mut shared = shared.0.lock().unwrap();
            shared.screens.take().or_else(|| shared.spare.take())
        };
        let screens = match spare {
            Some(mut old) => {
                old.clone_from(screens);
                old
            }
            None => screens.clone(),
        };
        let mut shared = shared.0.lock().unwrap();
        shared.screens = Some(screens);
        if shared.paused {
            tell();
        }
    })
}

/// Writes picture number `frame` to a file, for looking at it without a window.
pub fn save_picture(path : String, frame : u32) -> Output {
    let mut count = 0;
    Box::new(move |screens| {
        count += 1;
        if count == frame && let Err(error) = std::fs::write(&path, bmp(&book(screens, THIN_GAP))) {
            eprintln!("{path} yazılamadı: {error}");
        }
    })
}

/// The simplest kind of BMP file: 32 bits per pixel, first line at the top.
fn bmp(picture : &[Shown]) -> Vec<u8> {
    const HEADERS : u32 = 54;
    let size = picture.len() as u32 * 4;
    let mut file = b"BM".to_vec();
    let mut put = |value : u32| file.extend(value.to_le_bytes());
    // File header, then BITMAPINFOHEADER; a negative height means top to bottom
    let width = picture.len() / BOOK_HEIGHT;
    let sizes = [HEADERS + size, 0, HEADERS, 40, width as u32, (BOOK_HEIGHT as u32).wrapping_neg()];
    sizes.into_iter().chain([32 << 16 | 1, 0, size, 0, 0, 0, 0]).for_each(&mut put);
    picture.iter().map(|pixel| pixel.color).for_each(put);
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(color : u32) -> Shown {
        Shown { color, ..Shown::default() }
    }

    /// The pen lands on the pixel that is drawn under the mouse, and only on
    /// the right page, with any gap.
    #[test]
    fn pen_matches_the_picture() {
        let screen = |n : u32| (0..(WIDTH * HEIGHT) as u32).map(|at| shown(n << 16 | at)).collect::<Vec<_>>();
        for (gap, line) in [(THIN_GAP, Some(LINE_COLOR)), (0, None), (HINGE, Some(0))] {
            let picture = book(&[screen(0), screen(1)], gap);
            let (width, right) = (book_width(gap), PAGE_WIDTH + gap as usize);
            assert_eq!(picture.len(), width * BOOK_HEIGHT);
            for (x, y) in [(right, 0), (width - 1, 255), (right + 58, 100)] {
                let (pen_x, pen_y) = pen(x as f32 + 0.5, y as f32 + 0.5, gap).unwrap();
                assert_eq!(picture[y * width + x].color, (1 << 16) + pen_y as u32 * 256 + pen_x as u32);
            }
            // The top left corner of the console is at the bottom left of a page
            assert_eq!((pen(right as f32, 255.0, gap), picture[255 * width].color), (Some((0, 0)), 0));
            let outside = [(right as f32 - 0.1, 10.0), (-1.0, 10.0), (width as f32, 10.0), (right as f32 + 8.0, 256.0)];
            assert_eq!(outside.map(|(x, y)| pen(x, y, gap)), [None; 4]);
            line.into_iter().for_each(|color| assert_eq!([picture[PAGE_WIDTH].color, picture[right - 1].color], [color; 2]));
        }
    }

    /// Two fingers feel like one in the middle, and each can be lifted alone.
    #[test]
    fn two_fingers() {
        let at = PhysicalPosition::new;
        let mut fingers = Vec::new();
        press(&mut fingers, Finger::Pinned, Some(at(1.0, 2.0)));
        press(&mut fingers, Finger::Mouse, Some(at(3.0, 4.0)));
        press(&mut fingers, Finger::Mouse, Some(at(5.0, 6.0)));
        assert!(fingers == [(Finger::Pinned, at(1.0, 2.0)), (Finger::Mouse, at(5.0, 6.0))]);
        press(&mut fingers, Finger::Pinned, None);
        assert!(fingers == [(Finger::Mouse, at(5.0, 6.0))]);
        let places = [(250, 48), (230, 144)];
        assert_eq!([2, 1, 0].map(|n| middle(places[..n].iter().copied())), [Some((240, 96)), Some((250, 48)), None]);
    }

    /// The pen of the gamepad goes with the mouse, its second finger does not,
    /// and both go up with their buttons.
    #[test]
    fn fingers_of_the_gamepad() {
        let at = PhysicalPosition::new;
        let mut fingers = Vec::new();
        follow(&mut fingers, &[Action::Pin, Action::Lid], at(1.0, 2.0));
        follow(&mut fingers, &[Action::Pin, Action::Press], at(3.0, 4.0));
        follow(&mut fingers, &[Action::Pin, Action::Press], at(5.0, 6.0));
        assert!(fingers == [(Finger::KeyMouse, at(5.0, 6.0)), (Finger::KeyPinned, at(1.0, 2.0))]);
        follow(&mut fingers, &[Action::Press], at(5.0, 6.0));
        assert!(fingers == [(Finger::KeyMouse, at(5.0, 6.0))]);
        follow(&mut fingers, &[], at(5.0, 6.0));
        assert!(fingers.is_empty());
        let steered = |motion| steered(at(10.0, 20.5), motion, PhysicalSize::new(100, 50));
        assert_eq!([steered([0.25, -0.5]), steered([-20.0, 99.0])], [at(10.25, 20.0), at(0.0, 49.0)]);
    }

    /// A finger on the left page is a stick where it came down. A tap is none, and the
    /// way back counts at once, also after a long way.
    #[test]
    fn walk_on_the_left_page() {
        let [up, down, left, right] = WALK;
        let same = |found : Vec<Action>, wanted : &[Action]| input(&found) == input(wanted) && found.len() == wanted.len();
        assert!(Walk::begin(Finger::Touch(1), (PAGE_WIDTH as f32, 50.0)).is_none());
        assert!(Walk::begin(Finger::Touch(1), (-1.0, 50.0)).is_none());
        let mut walk = Walk::begin(Finger::Touch(1), (100.0, 100.0)).unwrap();
        assert!(walk.pull((106.0, 95.0)).is_empty() && !walk.moves);
        assert!(same(walk.pull((102.0, 70.0)), &[up]) && walk.moves);
        assert!(same(walk.pull((125.0, 75.0)), &[up, right]));
        assert!(same(walk.pull((70.0, 105.0)), &[left]));
        assert!(same(walk.pull((100.0, 130.0)), &[down]));
        // Far beyond the length of the stick, and then a little back
        assert!(same(walk.pull((300.0, 100.0)), &[right]));
        assert!(walk.pull((262.0, 100.0)).is_empty());
        assert!(same(walk.pull((245.0, 100.0)), &[left]));
    }

    /// The mouse points at the same pixel in a window of any size.
    #[test]
    fn mouse_follows_the_size() {
        let place = Place { left : 100.0, top : 20.0, scale : 2.5 };
        let at = |x : f64, y : f64| in_book(PhysicalPosition::new(x, y), place);
        assert_eq!([at(100.0, 20.0), at(350.0, 145.0)], [(0.0, 0.0), (100.0, 50.0)]);
        assert_eq!(at(99.0, 20.0).0, -0.4);
    }

    fn link(input : Input, paused : bool) -> Link {
        Link::new((Mutex::new(Shared { screens : None, spare : None, input, paused }), Condvar::new()))
    }

    /// While the menu is open the window gets one more picture, and the game
    /// waits. Then it goes on with the newest input.
    #[test]
    fn menu_stops_the_game() {
        let shared = link(Input::default(), true);
        let (tell, told) = std::sync::mpsc::channel();
        let (mut output, mut player) = (output(shared.clone(), move || tell.send(()).unwrap()), player(shared.clone()));
        output(&[1, 2].map(|color| vec![shown(color); WIDTH * HEIGHT]));
        told.try_recv().unwrap();
        let game = std::thread::spawn(move || player());
        std::thread::sleep(5 * FRAME_TIME);
        assert!(!game.is_finished());
        let mut state = shared.0.lock().unwrap();
        assert!(state.screens.is_some());
        (state.paused, state.input.buttons) = (false, 5);
        shared.1.notify_one();
        drop(state);
        assert_eq!(game.join().unwrap().buttons, 5);
    }

    /// Alt and Enter fill the monitor, and Enter does not reach the game, also if
    /// Alt goes up first. Without Alt it does.
    #[test]
    fn alt_and_enter() {
        use KeyCode::{AltLeft, Enter, F11, KeyW};
        let mut keys = Vec::new();
        let steps = [(KeyW, true), (AltLeft, true), (Enter, true), (AltLeft, false), (Enter, false), (F11, true)];
        assert_eq!(steps.map(|(key, is_down)| key_changed(&mut keys, key, is_down)), [false, false, true, false, false, true]);
        assert_eq!(keys, [KeyW]);
        assert!(!key_changed(&mut keys, Enter, true));
        assert_eq!(keys, [KeyW, Enter]);
    }

    /// Several keys work together, also with the gamepad; one without an action
    /// does nothing.
    #[test]
    fn held_keys() {
        let settings = Settings::default();
        let held = [KeyCode::KeyF, KeyCode::KeyG, KeyCode::Space, KeyCode::ArrowUp, KeyCode::KeyW];
        let input = |keys : &[KeyCode], pads : &[Pad]| input(&super::held(&settings, keys, pads));
        assert!(input(&held, &[]) == Input { buttons : 1 << 0 | 1 << 4, lid_closed : true, ..Input::default() });
        assert!(input(&[KeyCode::KeyM], &[]) == Input { blowing : true, ..Input::default() });
        let both = input(&[KeyCode::ArrowUp], &[Pad::South, Pad::DPadUp, Pad::Mode]);
        assert!(both == Input { buttons : 1 << 0 | 1 << 4, ..Input::default() });
    }

    /// The game waits for the speed of the console, and gets the input.
    #[test]
    fn player_keeps_the_speed() {
        let input = Input { pen : Some((3, 4)), buttons : 5, ..Input::default() };
        let shared = link(input, false);
        let mut player = player(shared.clone());
        let start = Instant::now();
        assert!((0..6).all(|_| player() == input));
        assert!(start.elapsed() >= 5 * FRAME_TIME);
        output(shared.clone(), || panic!("nobody waits"))(&[1, 2].map(|color| vec![shown(color); WIDTH * HEIGHT]));
        let picture = book(&shared.0.lock().unwrap().screens.take().unwrap(), 0);
        assert_eq!([picture[PAGE_WIDTH - 1], picture[PAGE_WIDTH]], [1, 2].map(shown));
    }

    /// Faster while the player wants it, but not as fast as the PC can.
    #[test]
    fn faster() {
        let shared = link(Input { fast : true, ..Input::default() }, false);
        let mut player = player(shared);
        let start = Instant::now();
        (0..13).for_each(|_| _ = player());
        assert!((4 * FRAME_TIME..9 * FRAME_TIME).contains(&start.elapsed()), "{:?}", start.elapsed());
    }

    /// The size fields of the file are right.
    #[test]
    fn bmp_size() {
        let pixels = book_width(THIN_GAP) * BOOK_HEIGHT;
        let file = bmp(&vec![shown(0); pixels]);
        assert_eq!(&file[18..22], &(book_width(THIN_GAP) as u32).to_le_bytes()[..]);
        assert_eq!((file.len(), &file[2..6]), (54 + pixels * 4, &(file.len() as u32).to_le_bytes()[..]));
    }
}
