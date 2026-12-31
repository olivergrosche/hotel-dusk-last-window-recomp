//! The menu over the game, opened with F1: which key does what, how the
//! pictures look and how loud it is. Source of the calls: docs.rs/egui and docs.rs/egui-winit.

use crate::controls::{self, ACTIONS, Key, Settings};
use crate::front::{self, Front};
use crate::buttons::{Button, HAS_BUTTONS, Spot};
use crate::pad::Button as Pad;
use crate::screen::Drawing;
use egui::{Align2, Area, Color32, Event, FontId, Frame, Grid, Id, LayerId, Modal, Modifiers, Order, PointerButton, Pos2, Rect, RichText, ScrollArea, Slider, Stroke, Ui, ViewportId, vec2};
use egui_winit::State;
use hd_runtime::dialogue::Log;
use hd_runtime::language::LANGUAGES;
use hd_runtime::puzzle::SkipButton;
use hd_runtime::{Title, say};
use hd_runtime::settings::{GAME_LANGUAGES, GameLanguage};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};
use winit::dpi::PhysicalPosition;
use winit::event::{KeyEvent, WindowEvent};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::Window;

/// Between the rows, and between the columns.
const SPACING : [f32; 2] = [16.0, 8.0];

/// Wide enough for the longest text, so that nothing moves when a key changes.
const COLUMN : f32 = 96.0;

/// How wide the settings are on the first page.
const SETTINGS_WIDTH : f32 = 700.0;

/// How wide the list of what was said is, and how large its letters are.
const LOG_WIDTH : f32 = 640.0;
const LOG_LETTERS : f32 = 18.0;

/// Of the people in that list.
const NAME_COLOR : Color32 = Color32::from_rgb(255, 173, 115);

/// Around the menu.
const MARGIN : i8 = 16;

/// egui does not know what the graphics card can do. The picture of the first page is
/// wider than what it expects.
const LARGEST_TEXTURE : usize = 4096;

/// How large the ring of the pointer is.
const POINTER : f32 = 9.0;

/// So long the game begins with a hint about the menu, and so long the hint takes
/// to disappear after that.
const HINT_TIME : Duration = Duration::from_secs(10);
const HINT_FADE : Duration = Duration::from_secs(2);
/// How well it can be seen, from 0 to 1.
const HINT_OPACITY : f32 = 0.8;

pub struct Menu {
    pub is_open : bool,
    /// When the hint appeared.
    hint_start : Option<Instant>,
    /// The player has found the menu and needs no hint.
    is_known : bool,
    page : Page,
    /// Where the gamepad has moved the pen, if nothing else shows it.
    pub pointer : Option<PhysicalPosition<f64>>,
    /// The first page is shown, which gets the events like the menu.
    pub is_front : bool,
    /// Translates the events of the window for egui.
    state : State,
}

/// What the list of the actions is about.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Device {
    #[cfg_attr(not(target_os = "android"), default)]
    Keyboard,
    #[cfg_attr(target_os = "android", default)]
    Gamepad,
}

/// Before the game the first page shows the two halves of the menu one by one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Part {
    #[default]
    All,
    Settings,
    Controls,
}

/// What the menu shows besides the settings.
#[derive(Default)]
struct Page {
    /// The language in which the game was started.
    started : GameLanguage,
    /// What was said, and whether that is shown instead of the settings.
    log : Log,
    shows_log : bool,
    part : Part,
    device : Device,
    /// The action that gets the next key or button.
    waiting : Option<usize>,
    /// Why the settings could not be saved.
    error : Option<String>,
    /// The player wants to leave the game.
    quits : bool,
    /// The player wants to play the other one, which is not `title`.
    changes_game : bool,
    /// The player wants to go back to the first page.
    leaves : bool,
    title : Title,
    /// Skips the puzzle that is open.
    skip : Arc<SkipButton>,
    /// The player pressed that button and has to say whether they mean it.
    asks : bool,
}

impl Menu {
    /// `started` is the language in which the game starts now.
    pub fn new(window : &Window, title : Title, started : GameLanguage, skip : Arc<SkipButton>, log : Log) -> Menu {
        let state = State::new(egui::Context::default(), ViewportId::ROOT, window, None, None, Some(LARGEST_TEXTURE));
        Menu { is_open : false, hint_start : None, is_known : false, page : Page { title, started, skip, log, ..Page::default() }, pointer : None, is_front : false, state }
    }

    /// This game starts now, in this language.
    pub fn begin(&mut self, title : Title, started : GameLanguage) {
        (self.page.title, self.page.started) = (title, started);
    }

    /// Opens a part of the menu before the game.
    pub fn open_part(&mut self, part : Part) {
        self.set_open(true);
        self.page.part = part;
        self.is_known = false;
    }

    /// One picture of the first page, with the menu if that is open.
    pub fn draw_front(&mut self, window : &Window, front : &mut Front, settings : &mut Settings) -> Drawing {
        let Menu { is_open, page, state, pointer, .. } = self;
        picture(state, window, |ui| {
            front.show(ui, *is_open);
            if *is_open {
                *is_open = page.show(ui, settings);
            }
            if *is_open || front.has_sheet() {
                front::show_focus(ui.ctx());
            }
            show_pointer(ui, *pointer);
        })
    }

    /// The game has its first picture.
    pub fn leave_front(&mut self) {
        self.is_front = false;
        front::uncolor(self.state.egui_ctx());
    }

    /// Lets the gamepad go through the buttons of egui, and press one of them.
    pub fn walk(&mut self, window : &Window, key : egui::Key) {
        // The first step only finds the first button
        let has_focus = self.state.egui_ctx().memory(|memory| memory.focused().is_some());
        let key = if has_focus || key == egui::Key::Enter { key } else { egui::Key::Tab };
        let event = |pressed| Event::Key { key, physical_key : None, pressed, repeat : false, modifiers : Modifiers::NONE };
        self.state.egui_input_mut().events.extend([event(true), event(false)]);
        window.request_redraw();
    }

    pub fn set_open(&mut self, open : bool) {
        self.is_open = open;
        self.is_known = true;
        self.page = Page { title : self.page.title, started : self.page.started, device : self.page.device, skip : self.page.skip.clone(), log : self.page.log.clone(), ..Page::default() };
    }

    /// Opens the list of what was said, or closes it. While the settings are
    /// open nothing happens.
    pub fn toggle_log(&mut self) {
        if !self.is_open || self.page.shows_log {
            let was_known = self.is_known;
            self.set_open(!self.is_open);
            self.page.shows_log = self.is_open;
            self.is_known = was_known;
        }
    }

    /// The next key is for the menu, whatever it does otherwise.
    pub fn takes_key(&self) -> bool {
        self.is_open && self.page.waiting.is_some()
    }

    /// The player wants the other game. Only true once.
    pub fn changes_game(&mut self) -> bool {
        let changes = std::mem::take(&mut self.page.changes_game);
        self.page.quits |= changes;
        changes
    }

    /// The same for the first page.
    pub fn leaves(&mut self) -> bool {
        let leaves = std::mem::take(&mut self.page.leaves);
        self.page.quits |= leaves;
        leaves
    }

    pub fn quits(&self) -> bool {
        self.page.quits
    }

    /// A button of the gamepad was pressed while the menu is open. False if the
    /// menu does not need it.
    pub fn pad(&mut self, pad : Pad, settings : &mut Settings) -> bool {
        self.page.pad(pad, settings)
    }

    /// The gamepad presses what is under the mouse, or lets it go.
    pub fn click(&mut self, window : &Window, mouse : PhysicalPosition<f64>, pressed : bool) {
        let scale = egui_winit::pixels_per_point(self.state.egui_ctx(), window);
        let pos = Pos2::new(mouse.x as f32, mouse.y as f32) / scale;
        let button = Event::PointerButton { pos, button : PointerButton::Primary, pressed, modifiers : Modifiers::NONE };
        self.state.egui_input_mut().events.extend([Event::PointerMoved(pos), button]);
        window.request_redraw();
    }

    pub fn set_error(&mut self, error : Option<String>) {
        self.page.error = error;
    }

    /// Has to see all events, also while the menu is closed: where the mouse is
    /// counts as soon as it opens. Escape closes it.
    pub fn event(&mut self, window : &Window, event : &WindowEvent, settings : &mut Settings) {
        if !self.is_open && !self.is_front {
            let _ = self.state.on_window_event(window, event);
            let _ = self.state.take_egui_input(window);
            return;
        }
        if let WindowEvent::KeyboardInput { event : key, is_synthetic : false, .. } = event
            && let PhysicalKey::Code(code) = key.physical_key
            && key.state.is_pressed()
            && self.is_open
            && (self.page.waiting.is_some() || code == KeyCode::Escape)
        {
            let typed = letter(key);
            if !key.repeat {
                self.is_open = self.page.key(code, typed, settings);
                window.request_redraw();
            }
        } else if self.state.on_window_event(window, event).repaint && *event != WindowEvent::RedrawRequested {
            // After a redraw, `draw` knows whether another one is needed
            window.request_redraw();
        }
    }

    /// One picture of the menu. The player may change the settings or close
    /// the menu in it.
    pub fn draw(&mut self, window : &Window, settings : &mut Settings) -> Drawing {
        let Menu { is_open, page, state, pointer, .. } = self;
        picture(state, window, |ui| {
            *is_open &= page.show(ui, settings);
            show_pointer(ui, *pointer);
        })
    }

    /// Says how the menu opens, but only at the start of the game and until the
    /// player opens it.
    pub fn hint(&mut self, window : &Window) -> Option<Drawing> {
        let start = *self.hint_start.get_or_insert_with(Instant::now);
        let opacity = hint_opacity(start.elapsed()).filter(|_| !self.is_known)?;
        Some(picture(&mut self.state, window, |ui| show_hint(ui, opacity)))
    }

    /// The buttons on the screen, brighter while they are `pushed`.
    pub fn buttons(&mut self, window : &Window, spots : &[Spot], pushed : &[Button]) -> Drawing {
        let pointer = self.pointer;
        picture(&mut self.state, window, |ui| {
            let scale = ui.ctx().pixels_per_point();
            for spot in spots {
                let light = if pushed.contains(&spot.button) { 110 } else { 40 };
                let middle = Pos2::new(spot.middle.0, spot.middle.1) / scale;
                let size = vec2(spot.half.0, spot.half.1) * 1.9 / scale;
                let painter = ui.ctx().layer_painter(LayerId::background());
                // Dark below, for when it lies on a white page
                painter.rect_filled(Rect::from_center_size(middle, size), size.y * 0.2, Color32::from_black_alpha(140));
                painter.rect_filled(Rect::from_center_size(middle, size), size.y * 0.2, Color32::from_white_alpha(light));
                painter.text(middle, Align2::CENTER_CENTER, spot.button.label(), FontId::proportional(size.x * 0.24), Color32::from_white_alpha(200));
            }
            show_pointer(ui, pointer);
        })
    }

    /// Only this text, in the middle of the window.
    pub fn note(&mut self, window : &Window, text : &str) -> Drawing {
        picture(&mut self.state, window, |ui| _ = ui.centered_and_justified(|ui| ui.heading(text)))
    }
}

/// What the key writes without Shift and the like.
fn letter(key : &KeyEvent) -> Option<char> {
    #[cfg(not(target_os = "android"))]
    let key = winit::platform::modifier_supplement::KeyEventExtModifierSupplement::key_without_modifiers(key);
    #[cfg(target_os = "android")]
    let key = &key.logical_key;
    key.to_text().and_then(|text| text.chars().next())
}

/// A ring where the stick of the gamepad has moved the pen, for devices that show no
/// mouse.
fn show_pointer(ui : &Ui, pointer : Option<PhysicalPosition<f64>>) {
    let Some(pointer) = pointer else { return };
    let at = Pos2::new(pointer.x as f32, pointer.y as f32) / ui.ctx().pixels_per_point();
    let painter = ui.ctx().layer_painter(LayerId::new(Order::Tooltip, Id::unique("pointer")));
    painter.circle_stroke(at, POINTER, Stroke::new(5.0, Color32::BLACK));
    painter.circle_stroke(at, POINTER, Stroke::new(2.5, NAME_COLOR));
    painter.circle_filled(at, 2.0, NAME_COLOR);
}

/// How well the hint can be seen after this time; None when it is over.
fn hint_opacity(time : Duration) -> Option<f32> {
    let left = (HINT_TIME + HINT_FADE).checked_sub(time)?;
    Some((left.as_secs_f32() / HINT_FADE.as_secs_f32()).min(1.0) * HINT_OPACITY)
}

/// At the bottom between the pages, where it hides nothing if the gap is wide.
fn show_hint(ui : &Ui, opacity : f32) {
    let place = Area::new(Id::unique("hint")).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -f32::from(MARGIN))).interactable(false);
    place.show(ui.ctx(), |ui| {
        ui.set_opacity(opacity);
        Frame::popup(ui.style()).show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(say!("F1: menü", "F1: menu" | "F1: Menü")).size(26.0).strong());
                ui.label(RichText::new("Gamepad: Start + Select").size(15.0));
            });
        });
    });
}

/// Lets egui draw what `content` puts into the window.
fn picture(state : &mut State, window : &Window, content : impl FnMut(&mut Ui)) -> Drawing {
    let input = state.take_egui_input(window);
    let context = state.egui_ctx().clone();
    let output = context.run_ui(input, content);
    state.handle_platform_output(window, output.platform_output);
    // Something still moves
    if output.viewport_output.values().any(|view| view.repaint_delay.is_zero()) {
        window.request_redraw();
    }
    let shapes = context.tessellate(output.shapes, output.pixels_per_point);
    Drawing { shapes, textures : output.textures_delta, pixels_per_point : output.pixels_per_point }
}

impl Page {
    /// A key was pressed that is not for egui. False if that closes the menu.
    fn key(&mut self, code : KeyCode, typed : Option<char>, settings : &mut Settings) -> bool {
        let Some(action) = self.waiting else { return code != KeyCode::Escape };
        if code == KeyCode::Escape {
            self.waiting = None;
        } else if self.device == Device::Keyboard && let Some(key) = Key::new(code, typed) {
            settings.set_key(action, key);
            self.waiting = None;
        }
        true
    }

    fn pad(&mut self, pad : Pad, settings : &mut Settings) -> bool {
        let action = self.waiting.take_if(|_| self.device == Device::Gamepad);
        action.into_iter().for_each(|action| settings.set_pad(action, pad));
        action.is_some()
    }

    /// False if the player closes the menu.
    fn show(&mut self, ui : &mut Ui, settings : &mut Settings) -> bool {
        if self.shows_log {
            return self.show_log(ui);
        }
        let part = self.part;
        let content = |ui : &mut Ui| {
            if part != Part::Settings {
                ui.heading(if HAS_BUTTONS { "Gamepad".into() } else { say!("Kontroller", "Controls" | "Steuerung") });
                // Hardly anybody has a keyboard at a phone
                if !HAS_BUTTONS {
                    ui.horizontal(|ui| {
                        for (device, name) in [(Device::Keyboard, say!("Klavye", "Keyboard" | "Tastatur")), (Device::Gamepad, "Gamepad".into())] {
                            if ui.selectable_value(&mut self.device, device, name).changed() {
                                self.waiting = None;
                            }
                        }
                    });
                }
                ui.add_space(SPACING[1]);
                // Two actions next to each other, so that it is not too high
                let keys = Grid::new("keys").num_columns(6).min_col_width(COLUMN).spacing(SPACING).show(ui, |ui| {
                    for row in 0..ACTIONS.div_ceil(2) {
                        [row, row + ACTIONS.div_ceil(2)].into_iter().filter(|&n| n < ACTIONS).for_each(|n| self.row(ui, n, settings));
                        ui.end_row();
                    }
                });
                // The lines below would take the whole window
                ui.set_max_width(keys.response.rect.width());
                ui.add_space(SPACING[1]);
                ui.weak(match self.device {
                    Device::Keyboard => say!(
                        "Sol fare düğmesi kalem, sağ fare düğmesi ikinci parmak. W, A, S, D de yürütür, başka bir iş vermediysen.",
                        "The left mouse button is the pen, the right one a second finger. You can also walk with W, A, S and D, unless you give those keys another action." | "Die linke Maustaste ist der Stift, die rechte ein zweiter Finger. Laufen kannst du auch mit W, A, S und D, solange du die Tasten nicht anders belegst."
                    ),
                    Device::Gamepad => say!(
                        "Sol çubuk yön tuşlarıyla aynı işi yapar, sağ çubuk kalemi gezdirir. Start ve Select birlikte bu menüyü açar, A tıklar.",
                        "The left stick works like the D-pad, the right stick moves the pen. In a game, press Start and Select together to open the menu, and A to select something there." | "Mit dem linken Stick läufst du wie mit dem Steuerkreuz, mit dem rechten bewegst du den Stift. Start und Select zusammen öffnen im Spiel das Menü. Dort wählst du mit A aus."
                    ),
                });
                // Nobody finds this out alone
                ui.weak(if HAS_BUTTONS { say!("İki şeyi birlikte itmek için iki parmak kullan.", "To move two things at the same time, use two fingers." | "Wenn du zwei Dinge gleichzeitig verschieben musst, nimm zwei Finger.") } else { say!(
                    "İki şeyi birlikte itmek için: birinin üstünde ikinci parmağı basılı tut, öbürüne kalemle bas ve kalemi it.",
                    "To move two things at the same time, hold one with the second finger and drag the other with the pen." | "Wenn du zwei Dinge gleichzeitig verschieben musst, halte das eine mit dem zweiten Finger fest und ziehe das andere mit dem Stift."
                ) });
            }
            if part == Part::All {
                ui.separator();
            }
            if part != Part::Controls {
                if part == Part::Settings {
                    ui.heading(say!("Ayarlar", "Settings" | "Einstellungen"));
                    ui.add_space(SPACING[1]);
                    // Otherwise the line below would take the whole window
                    ui.set_max_width(SETTINGS_WIDTH.min(ui.available_width()));
                }
                ui.horizontal(|ui| {
                    ui.checkbox(&mut settings.sharp, say!("Karakterleri ve çizimleri keskinleştir", "Sharpen characters and drawings" | "Figuren und Zeichnungen schärfen"));
                    ui.checkbox(&mut settings.text, say!("Yazıları yumuşat", "Smooth text" | "Schrift glätten"));
                });
                ui.horizontal(|ui| {
                    ui.checkbox(&mut settings.soft, say!("3D dokuları yumuşat", "Smooth 3D textures" | "3D-Texturen glätten"));
                    ui.checkbox(&mut settings.instant, say!("Yazılar hemen görünsün", "Show text immediately" | "Text sofort anzeigen"));
                });
                if !HAS_BUTTONS {
                    ui.checkbox(&mut settings.full, say!("Tam ekran (F11 ya da Alt+Enter)", "Full screen (F11 or Alt+Enter)" | "Vollbild (F11 oder Alt+Enter)"));
                }
                ui.horizontal(|ui| {
                    ui.label(say!("Sayfaların arası", "Gap between the pages" | "Abstand der Seiten"));
                    ui.add(Slider::new(&mut settings.gap, 0..=controls::HINGE));
                    ui.weak(say!("64: iki sayfaya yayılan resimler hizalanır", "At 64, pictures across both pages line up" | "Bei 64 passen doppelseitige Bilder zusammen"));
                });
                ui.horizontal(|ui| {
                    ui.label(say!("Sayfaların boyu", "Size of the pages" | "Größe der Seiten"));
                    ui.add(Slider::new(&mut settings.size, controls::SMALLEST..=100).prefix(say!("%", "" | "")).suffix(say!("", "%" | " %")));
                    if HAS_BUTTONS {
                        ui.checkbox(&mut settings.covers, say!("Düğmeler sayfaların üstünde olabilir", "Buttons may cover the pages" | "Knöpfe dürfen die Seiten verdecken"));
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(say!("Ses", "Volume" | "Lautstärke"));
                    ui.add(Slider::new(&mut settings.volume, 0..=100).prefix(say!("%", "" | "")).suffix(say!("", "%" | " %")));
                    ui.checkbox(&mut settings.rumble, say!("Gamepad titreşsin", "Gamepad rumble" | "Gamepad vibriert"));
                    // It is only in one of the games
                    if part == Part::Settings || self.title == Title::HotelDusk {
                        ui.checkbox(&mut settings.lobby, say!("Hotel Dusk'ta lobi müziği", "Lobby music in Hotel Dusk" | "Lobby-Musik in Hotel Dusk"));
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Menu language / Menüsprache / Menü dili");
                    for (language, _, name) in LANGUAGES {
                        ui.radio_value(&mut settings.menu, language, name);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(say!("Oyunun dili", "Game language" | "Sprache des Spiels"));
                    for (game, _, name) in GAME_LANGUAGES {
                        ui.radio_value(&mut settings.game, game, name);
                    }
                    if part == Part::All && settings.game == self.started {
                        ui.weak(say!("Yeniden başlatınca değişir", "Changes after a restart" | "Ändert sich nach einem Neustart"));
                    }
                });
            }
            if part == Part::All && let Some((.., name)) = GAME_LANGUAGES.iter().find(|(game, ..)| *game == settings.game && *game != self.started) {
                // Otherwise it looks as if nothing had happened
                ui.colored_label(ui.visuals().warn_fg_color, say!(
                    "{name} için oyunu kaydet, kapat ve yeniden aç. O zamana kadar dil aynı kalır.",
                    "The new language ({name}) is used once you restart the game. Save your game first." | "Die neue Sprache ({name}) gilt erst, wenn du das Spiel neu startest. Speichere vorher deinen Spielstand."
                ));
            }
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.separator();
            if self.skip.enabled.load(Relaxed) && self.skip_row(ui) {
                return false;
            }
            ui.horizontal(|ui| {
                self.shows_log = part == Part::All && ui.button(say!("Konuşma geçmişi", "Past dialogue" | "Dialogverlauf")).clicked();
                if ui.button(say!("Varsayılana dön", "Reset to defaults" | "Zurücksetzen")).clicked() {
                    settings.reset();
                    self.waiting = None;
                }
                // On a phone the first page of the app asks for the game
                if cfg!(feature = "package") && !HAS_BUTTONS && part == Part::All && crate::player::has_front() {
                    self.leaves |= ui.button(say!("Başlangıç sayfası", "Start page" | "Startbildschirm")).clicked();
                } else if cfg!(feature = "package") && !HAS_BUTTONS && part == Part::All {
                    let name = self.title.other().name();
                    self.changes_game |= ui.button(say!("{name} oyna", "Play {name}" | "{name} spielen")).clicked();
                }
                self.quits |= part == Part::All && ui.button(say!("Oyundan çık", "Quit the game" | "Spiel beenden")).clicked();
                !ui.button(if HAS_BUTTONS || part != Part::All { say!("Kapat", "Close" | "Schließen") } else { say!("Kapat (F1)", "Close (F1)" | "Schließen (F1)") }).clicked()
            }).inner
        };
        let room = ui.ctx().content_rect().size() * 0.9;
        let in_modal = |ui : &mut Ui| {
            ui.set_max_size(room);
            // A small window cannot show everything at once
            ScrollArea::both().show(ui, content).inner
        };
        let frame = Frame::popup(ui.style()).inner_margin(MARGIN);
        Modal::new(Id::unique("menu")).frame(frame).show(ui.ctx(), in_modal).inner
    }

    /// What was said, with the newest at the bottom, where the list begins. False
    /// if the player closes it.
    fn show_log(&self, ui : &mut Ui) -> bool {
        let room = ui.ctx().content_rect().size();
        let content = |ui : &mut Ui| {
            ui.set_width(LOG_WIDTH.min(room.x * 0.9));
            ui.heading(say!("Konuşma geçmişi", "Past dialogue" | "Dialogverlauf"));
            ui.separator();
            let log = self.log.lock().unwrap();
            if log.is_empty() {
                ui.weak(say!("Henüz kimse konuşmadı.", "What people say will be listed here." | "Hier steht später, was gesagt wurde."));
            }
            // The rest is for the heading and the button
            let list = ScrollArea::vertical().max_height(room.y * 0.9 - 130.0).auto_shrink([false, true]).stick_to_bottom(true);
            list.show(ui, |ui| {
                for saying in log.iter() {
                    let text = RichText::new(&saying.text).size(LOG_LETTERS).color(ui.visuals().strong_text_color());
                    if let Some(name) = saying.speaker {
                        ui.label(RichText::new(name).color(NAME_COLOR));
                    }
                    ui.label(if saying.thought || saying.speaker.is_none() { text.italics() } else { text });
                    ui.add_space(SPACING[1]);
                }
            });
            ui.separator();
            !ui.button(say!("Kapat", "Close" | "Schließen")).clicked()
        };
        let frame = Frame::popup(ui.style()).inner_margin(MARGIN);
        Modal::new(Id::unique("log")).frame(frame).show(ui.ctx(), content).inner
    }

    /// For players who cannot get on in a puzzle. True if they skip it.
    fn skip_row(&mut self, ui : &mut Ui) -> bool {
        ui.horizontal(|ui| {
            if !self.asks {
                self.asks = ui.button(say!("Bulmacayı atla", "Skip this puzzle" | "Dieses Rätsel überspringen")).clicked();
                return false;
            }
            ui.label(say!("Bulmaca çözülmüş sayılacak. Atlansın mı?", "The puzzle will count as solved. Do you really want to skip it?" | "Das Rätsel gilt dann als gelöst. Wirklich überspringen?"));
            let skips = ui.button(say!("Evet, atla", "Yes, skip it" | "Ja, überspringen")).clicked();
            self.asks = !ui.button(say!("Hayır", "No" | "Nein")).clicked();
            self.skip.pressed.store(skips, Relaxed);
            skips
        }).inner
    }

    /// An action, its key and the button for another key.
    fn row(&mut self, ui : &mut Ui, action : usize, settings : &Settings) {
        ui.label(controls::name(action));
        if self.waiting == Some(action) {
            ui.label(RichText::new(say!("bir tuşa bas…", "press a key…" | "Drück eine Taste …")).color(ui.visuals().warn_fg_color));
            if ui.button(say!("vazgeç", "cancel" | "abbrechen")).clicked() {
                self.waiting = None;
            }
        } else {
            ui.strong(match self.device {
                Device::Keyboard => settings.key(action).label(),
                Device::Gamepad => settings.pad(action).into(),
            });
            if ui.button(say!("değiştir", "change" | "ändern")).clicked() {
                self.waiting = Some(action);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, RawInput, Shape};
    use hd_runtime::language::Language;

    /// The menu without a window.
    #[derive(Default)]
    struct Player {
        context : Context,
        page : Page,
        settings : Settings,
        closed : bool,
    }

    impl Player {
        /// Shows the menu and gives the texts in it back, each with a place
        /// inside of it.
        fn look(&mut self, events : Vec<Event>) -> Vec<(String, Pos2)> {
            let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0)));
            let input = RawInput { events, screen_rect, ..RawInput::default() };
            let mut output = self.context.run_ui(input, |ui| self.closed |= !self.page.show(ui, &mut self.settings));
            let shapes = std::mem::take(&mut output.shapes);
            output.drop_without_applying_deltas();
            let text = |shape : Shape| match shape {
                Shape::Text(text) => Some((text.galley.text().to_string(), text.visual_bounding_rect().center())),
                _ => None,
            };
            shapes.into_iter().filter_map(|shape| text(shape.shape)).collect()
        }

        /// Clicks on the text number `n` of those that say `text`.
        fn click(&mut self, text : &str, n : usize) {
            // The first pictures only measure how large everything is
            (0..3).for_each(|_| _ = self.look(vec![]));
            let pos = self.look(vec![]).into_iter().filter(|(found, _)| found == text).nth(n).unwrap().1;
            let button = |pressed| Event::PointerButton { pos, button : PointerButton::Primary, pressed, modifiers : Modifiers::NONE };
            self.look(vec![Event::PointerMoved(pos)]);
            self.look(vec![button(true)]);
            self.look(vec![button(false)]);
        }
    }

    /// The hint stays, fades and is gone.
    #[test]
    fn hint_disappears() {
        let after = |seconds| hint_opacity(Duration::from_secs(seconds));
        assert_eq!([0, 10, 11, 13].map(after), [Some(HINT_OPACITY), Some(HINT_OPACITY), Some(HINT_OPACITY / 2.0), None]);
    }

    /// Each button changes the key of the action next to it, and Escape
    /// changes nothing.
    #[test]
    fn change_keys() {
        let mut player = Player::default();
        // The buttons are found line by line
        for (n, action) in [(0, 0), (1, 9), (17, 17)] {
            player.click("change", n);
            assert_eq!(player.page.waiting, Some(action));
            assert!(player.page.key(KeyCode::Escape, None, &mut player.settings));
            assert_eq!((player.page.waiting, &player.settings), (None, &Settings::default()));
        }
        player.click("change", 0);
        // F1 cannot be chosen: still waiting
        assert!(player.page.key(KeyCode::F1, None, &mut player.settings));
        assert_eq!(player.page.waiting, Some(0));
        assert!(player.page.key(KeyCode::KeyG, Some('g'), &mut player.settings));
        assert_eq!((player.page.waiting, player.settings.key(0).label().as_str()), (None, "G"));
        assert!(player.look(vec![]).iter().any(|(text, _)| text == "G"));
        assert!(!player.page.key(KeyCode::Escape, None, &mut player.settings));
    }

    /// The page of the gamepad waits for its buttons, not for keys.
    #[test]
    fn change_buttons() {
        let mut player = Player::default();
        assert!(!player.page.pad(Pad::East, &mut player.settings));
        player.click("change", 0);
        assert!(!player.page.pad(Pad::East, &mut player.settings));
        assert_eq!((player.page.waiting, &player.settings), (Some(0), &Settings::default()));
        player.click("Gamepad", 0);
        assert_eq!(player.page.waiting, None);
        player.click("change", 0);
        assert!(player.page.key(KeyCode::KeyG, Some('g'), &mut player.settings));
        assert_eq!(player.page.waiting, Some(0));
        assert!(player.page.pad(Pad::East, &mut player.settings));
        assert_eq!((player.page.waiting, player.settings.pad(0), player.settings.pad(1)), (None, "B / Circle", "A / Cross"));
        assert_eq!(player.settings.key(0), Settings::default().key(0));
    }

    /// The button is only there during a puzzle, and asks before it does
    /// something.
    #[test]
    fn skip_a_puzzle() {
        let mut player = Player::default();
        assert!(!player.look(vec![]).iter().any(|(text, _)| text == "Skip this puzzle"));
        let skip = player.page.skip.clone();
        skip.enabled.store(true, Relaxed);
        player.click("Skip this puzzle", 0);
        player.click("No", 0);
        player.click("Skip this puzzle", 0);
        assert!(!skip.pressed.load(Relaxed) && !player.closed);
        player.click("Yes, skip it", 0);
        assert!(skip.pressed.load(Relaxed) && player.closed);
    }

    /// The button shows what was said, with the names, instead of the settings.
    #[test]
    fn past_dialogue() {
        let mut player = Player::default();
        let has = |player : &mut Player, text : &str| {
            // As in `click`: a list that is new is only measured at first
            (0..3).for_each(|_| _ = player.look(vec![]));
            player.look(vec![]).iter().any(|(found, _)| found == text)
        };
        player.click("Past dialogue", 1);
        assert!(has(&mut player, "What people say will be listed here.") && !has(&mut player, "Controls"));
        let saying = |speaker, text : &str| hd_runtime::dialogue::Saying { speaker, thought : false, text : text.into() };
        player.page.log.lock().unwrap().extend([saying(None, "December, 1979"), saying(Some("Louis"), "Hey, man.")]);
        assert!(["December, 1979", "Louis", "Hey, man."].iter().all(|text| has(&mut player, text)));
        player.click("Close", 0);
        assert!(player.closed);
    }

    /// Another language needs a restart, and the menu says so until the player
    /// takes the old one again.
    #[test]
    fn language_after_a_restart() {
        let mut player = Player { page : Page { started : GameLanguage::German, ..Page::default() }, ..Player::default() };
        player.settings.game = GameLanguage::German;
        let mut says = |choice : &str, n : usize| {
            player.click(choice, n);
            let texts = player.look(vec![]);
            ["The new language (Italiano)", "Changes after"].map(|start| texts.iter().any(|(text, _)| text.starts_with(start)))
        };
        assert_eq!([says("Italiano", 0), says("Deutsch", 1)], [[true, false], [false, true]]);
    }

    /// The other buttons do what they say.
    #[test]
    fn other_buttons() {
        let mut player = Player::default();
        player.click("Smooth 3D textures", 0);
        player.click("Sharpen characters and drawings", 0);
        player.click("Smooth text", 0);
        player.click("Show text immediately", 0);
        assert!(std::mem::take(&mut player.settings.instant));
        player.click("Gamepad rumble", 0);
        assert!(std::mem::take(&mut player.settings.rumble));
        player.click("Lobby music in Hotel Dusk", 0);
        assert!(!std::mem::replace(&mut player.settings.lobby, true));
        player.click("Full screen (F11 or Alt+Enter)", 0);
        assert!(player.settings.soft && !player.settings.sharp && player.settings.text && player.settings.full);
        player.click("change", 0);
        player.click("cancel", 0);
        assert_eq!(player.page.waiting, None);
        player.click("Reset to defaults", 0);
        assert!(player.settings.full && !player.settings.soft && player.settings.sharp && !player.settings.text && !player.closed);
        assert_eq!(player.settings.menu, Language::English);
        player.click("Türkçe", 0);
        assert_eq!(player.settings.menu, Language::Turkish);
        player.click("Français", 0);
        assert_eq!(player.settings.game, GameLanguage::French);
        player.click("Close (F1)", 0);
        assert!(player.closed && !player.page.quits);
        player.click("Quit the game", 0);
        assert!(player.page.quits);
    }
}
