//! The first page: a picture with a half for each game, like the two pages of the
//! console, and a small menu. It is drawn for this program in code and shows nothing
//! from the games. The same on a PC and on a phone, for mouse, finger, keys and gamepad.

use crate::player::{self, Wish};
use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
use egui::{Align2, Color32, ColorImage, Context, FontData, FontFamily, FontId, Frame, Id, LayerId, Modal, Order, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Style, TextStyle, TextureHandle, TextureOptions, Theme, Ui, Visuals, pos2, vec2};
use hd_rom::TITLES;
use hd_runtime::{Title, say};

/// The size of the picture. Its middle is the fold. A window sees at least `NARROW` of
/// its width, so that both titles have room.
const PICTURE : [f32; 2] = [2600.0, 1200.0];
const NARROW : f32 = 1920.0;

const INK : Color32 = Color32::from_rgb(59, 34, 51);
const PALE_INK : Color32 = Color32::from_rgb(109, 74, 86);
const RED : Color32 = Color32::from_rgb(207, 74, 49);
const PAPER : Color32 = Color32::from_rgb(246, 233, 207);
/// Of buttons and the like on it.
const FIELD : Color32 = Color32::from_rgb(230, 209, 173);
const FIELD_HOVERED : Color32 = Color32::from_rgb(219, 192, 148);

/// Where things are, in pixels of the picture: from the left edge of a half, and from
/// the top.
const LEFT : f32 = 66.0;
const TITLE : (f32, f32) = (914.0, 111.0);
const SUBTITLE : (f32, f32) = (1000.0, 35.0);
const PLAY : Rect = Rect { min : pos2(669.0, 889.0), max : pos2(897.0, 973.0) };
const ENTRIES : (f32, f32) = (1085.0, 37.0);
const COLUMN : f32 = 300.0;
const MESSAGE : f32 = 1156.0;

/// What can be chosen: the two games, and then the menu below them.
const GAMES : usize = 2;
const ALL : usize = 8;

/// What the player wants from the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Choice {
    Play(Title),
    Settings,
    Controls,
    Files(Wish),
    /// Opens the folder with all files of the program.
    #[cfg_attr(target_os = "android", allow(dead_code))]
    Folder,
    Quit,
}

/// A page on top of this one.
#[derive(Clone, Copy, PartialEq)]
enum Sheet {
    Saves,
    Help,
    /// The message, if it is long.
    Message,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Accept,
}

pub struct Front {
    picture : Option<TextureHandle>,
    has_rom : [bool; 2],
    has_save : [bool; 2],
    chosen : usize,
    /// The half whose button is filled.
    game : usize,
    sheet : Option<Sheet>,
    /// What happened to the last wish, or why the game stopped.
    pub message : Option<String>,
    /// This game starts now.
    pub starts : Option<Title>,
    choice : Option<Choice>,
}

fn title_font() -> FontFamily {
    FontFamily::Name("title".into())
}

fn text_font() -> FontFamily {
    FontFamily::Name("text".into())
}

fn bold_font() -> FontFamily {
    FontFamily::Name("bold".into())
}

/// The size and the bytes of a picture that is a part of the program.
pub fn pixels(file : &[u8]) -> ([usize; 2], Vec<u8>) {
    let decoder = png::Decoder::new(std::io::Cursor::new(file));
    let mut reader = decoder.read_info().expect("the picture is a png");
    let mut bytes = vec![0; reader.output_buffer_size().expect("the picture is small")];
    let info = reader.next_frame(&mut bytes).expect("the picture is whole");
    bytes.truncate(info.buffer_size());
    ([info.width as usize, info.height as usize], bytes)
}

/// The picture, without transparent parts.
fn load() -> ColorImage {
    let (size, bytes) = pixels(include_bytes!("front/picture.png"));
    ColorImage::from_rgb(size, &bytes)
}

/// The fonts for this page, besides those that the menu has.
fn add_fonts(context : &Context) {
    let fonts : [(&str, &'static [u8]); 3] = [
        ("title", include_bytes!("front/SquadaOne-Regular.ttf")),
        ("text", include_bytes!("front/AlegreyaSans-Medium.ttf")),
        ("bold", include_bytes!("front/AlegreyaSans-Bold.ttf")),
    ];
    for (name, bytes) in fonts {
        let families = vec![InsertFontFamily { family : FontFamily::Name(name.into()), priority : FontPriority::Highest }];
        context.add_font(FontInsert::new(name, FontData::from_static(bytes), families));
    }
}

/// The pages that lie on the first one look like its paper.
fn color(style : &mut Style) {
    for (kind, size, family) in [(TextStyle::Body, 19.0, text_font()), (TextStyle::Button, 19.0, bold_font()), (TextStyle::Heading, 34.0, title_font()), (TextStyle::Small, 16.0, text_font())] {
        style.text_styles.insert(kind, FontId::new(size, family));
    }
    style.spacing.button_padding = vec2(10.0, 5.0);
    let mut visuals = Visuals::light();
    (visuals.window_fill, visuals.panel_fill, visuals.extreme_bg_color) = (PAPER, PAPER, Color32::WHITE);
    visuals.window_stroke = Stroke::new(2.0, INK);
    visuals.weak_text_color = Some(PALE_INK);
    (visuals.warn_fg_color, visuals.error_fg_color) = (RED, RED);
    visuals.selection.bg_fill = RED;
    visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    let widgets = &mut visuals.widgets;
    for (widget, fill) in [(&mut widgets.noninteractive, PAPER), (&mut widgets.inactive, FIELD), (&mut widgets.hovered, FIELD_HOVERED), (&mut widgets.active, FIELD_HOVERED), (&mut widgets.open, FIELD_HOVERED)] {
        (widget.bg_fill, widget.weak_bg_fill) = (fill, fill);
        widget.fg_stroke = Stroke::new(1.5, INK);
    }
    widgets.noninteractive.bg_stroke = Stroke::new(1.0, FIELD_HOVERED);
    widgets.inactive.bg_stroke = Stroke::new(1.0, PALE_INK);
    (widgets.hovered.bg_stroke, widgets.active.bg_stroke) = (Stroke::new(2.0, RED), Stroke::new(2.0, RED));
    style.visuals = visuals;
}

/// The game has a menu of its own, which is dark.
pub fn uncolor(context : &Context) {
    [Theme::Dark, Theme::Light].into_iter().for_each(|theme| context.set_style_of(theme, theme.default_style()));
}

/// How large the picture is in a window, and where its middle and its top are.
#[derive(Clone, Copy)]
struct Place {
    scale : f32,
    fold : f32,
    top : f32,
}

impl Place {
    /// The lower edge is always there, because the text is there. A wide window shows
    /// more of both sides, and a very wide one less sky.
    fn new(window : Rect) -> Place {
        let [width, height] = [window.width(), window.height()];
        let scale = (height / PICTURE[1]).min(width / NARROW).max(width / PICTURE[0]);
        Place { scale, fold : window.center().x, top : window.bottom() - PICTURE[1] * scale }
    }

    /// A place in one of the halves.
    fn at(self, half : usize, x : f32, y : f32) -> Pos2 {
        let left = if half == 0 { -NARROW / 2.0 } else { 0.0 };
        pos2(self.fold + (left + x) * self.scale, self.top + y * self.scale)
    }

    fn rect(self, half : usize, rect : Rect) -> Rect {
        Rect::from_min_max(self.at(half, rect.min.x, rect.min.y), self.at(half, rect.max.x, rect.max.y))
    }
}

/// A ring around what the keys or the gamepad have reached on the pages above.
pub fn show_focus(context : &Context) {
    let focused = context.memory(|memory| memory.focused()).and_then(|id| context.read_response(id));
    if let Some(focused) = focused {
        let painter = context.layer_painter(LayerId::new(Order::Tooltip, Id::unique("focus")));
        painter.rect_stroke(focused.rect.expand(3.0), 5.0, Stroke::new(2.5, RED), StrokeKind::Middle);
    }
}

/// Whether a message has room below the menu.
fn is_short(message : &str) -> bool {
    message.chars().count() <= 60 && !message.contains('\n')
}

fn entry(n : usize) -> String {
    match n {
        2 => say!("Ayarlar", "Settings" | "Einstellungen"),
        3 => say!("Kontroller", "Controls" | "Steuerung"),
        4 => say!("Kayıtlar", "Saved games" | "Spielstände"),
        5 => say!("ROM ekle", "Add a ROM" | "ROM hinzufügen"),
        6 => say!("Yardım", "Help" | "Hilfe"),
        _ => say!("Çık", "Quit" | "Beenden"),
    }
}

impl Front {
    pub fn new(message : Option<String>) -> Front {
        let mut front = Front { picture : None, has_rom : [false; 2], has_save : [false; 2], chosen : 0, game : 0, sheet : None, message, starts : None, choice : None };
        front.look();
        // The game that was played last
        if let Some(n) = player::last().and_then(|last| TITLES.iter().position(|title| *title == last)).filter(|n| front.has_rom[*n]) {
            (front.chosen, front.game) = (n, n);
        }
        front
    }

    /// Which files are there may have changed.
    pub fn look(&mut self) {
        self.has_rom = TITLES.map(|title| player::rom(title).is_some());
        self.has_save = TITLES.map(|title| player::save(title).is_some_and(|save| save.is_file()));
    }

    /// Only true once for each choice.
    pub fn choice(&mut self) -> Option<Choice> {
        self.choice.take()
    }

    pub fn has_sheet(&self) -> bool {
        self.sheet.is_some()
    }

    /// Closes what lies on this page. False if there was nothing.
    pub fn back(&mut self) -> bool {
        let sheet = self.sheet.take();
        if sheet == Some(Sheet::Message) {
            self.message = None;
        }
        sheet.is_some()
    }

    fn choose(&mut self, n : usize) {
        self.chosen = n;
        if n < GAMES {
            self.game = n;
        }
    }

    /// The arrow keys, or the gamepad.
    pub fn key(&mut self, key : Key) {
        if self.sheet.is_some() || self.starts.is_some() {
            return;
        }
        let (n, is_game) = (self.chosen, self.chosen < GAMES);
        // The three entries below a game belong to its half
        let next = match key {
            Key::Left if is_game => 0,
            Key::Right if is_game => 1,
            Key::Left => n.max(GAMES + 1) - 1,
            Key::Right => (n + 1).min(ALL - 1),
            Key::Down if is_game => GAMES + 3 * n,
            Key::Up if !is_game => (n - GAMES) / 3,
            Key::Up | Key::Down => n,
            Key::Accept => return self.accept(n),
        };
        self.choose(next);
    }

    fn accept(&mut self, n : usize) {
        self.message = None;
        self.choose(n);
        self.choice = match n {
            0 | 1 if self.has_rom[n] => Some(Choice::Play(TITLES[n])),
            0 | 1 | 5 => Some(Choice::Files(Wish::Rom)),
            2 => Some(Choice::Settings),
            3 => Some(Choice::Controls),
            4 | 6 => {
                self.sheet = Some(if n == 4 { Sheet::Saves } else { Sheet::Help });
                None
            }
            _ => Some(Choice::Quit),
        };
    }

    /// Draws everything. `is_covered` while the settings are open.
    pub fn show(&mut self, ui : &mut Ui, is_covered : bool) {
        let context = ui.ctx().clone();
        let picture = self.picture.get_or_insert_with(|| {
            add_fonts(&context);
            context.all_styles_mut(color);
            // The fonts are there from the next picture on
            context.request_repaint();
            context.load_texture("front", load(), TextureOptions::LINEAR)
        }).clone();
        if !context.fonts(|fonts| fonts.families().contains(&title_font())) {
            return;
        }
        if self.message.as_ref().is_some_and(|message| !is_short(message)) {
            self.sheet = Some(Sheet::Message);
        }
        let window = context.content_rect();
        let place = Place::new(window);
        let painter = ui.painter().clone();
        let size = vec2(PICTURE[0], PICTURE[1]) * place.scale;
        let whole = Rect::from_min_size(pos2(place.fold - size.x / 2.0, place.top), size);
        painter.image(picture.id(), whole, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
        // Above it in a high window: its first row again
        if place.top > window.top() {
            let sky = Rect::from_min_max(pos2(whole.min.x, window.min.y), pos2(whole.max.x, whole.min.y + 1.0));
            painter.image(picture.id(), sky, Rect::from_min_max(pos2(0.0, 0.5 / PICTURE[1]), pos2(1.0, 0.5 / PICTURE[1])), Color32::WHITE);
        }
        let is_free = !is_covered && self.sheet.is_none() && self.starts.is_none();
        let font = |size : f32, family| FontId::new(size * place.scale, family);
        // A mouse that rests must not take the choice away from the keys
        let moves = ui.input(|input| input.pointer.delta() != vec2(0.0, 0.0) || input.pointer.any_pressed());
        let mut clicked = None;
        for (half, title) in TITLES.into_iter().enumerate() {
            let (name, subtitle) = match title {
                Title::HotelDusk => ("HOTEL DUSK", "Room 215".to_string()),
                Title::LastWindow => ("LAST WINDOW", say!("The Secret of Cape West", "The Secret of Cape West" | "Das Geheimnis von Cape West")),
            };
            if !self.has_rom[half] {
                // The half of a game that is not there yet is pale
                let sides = [Rect::from_min_max(window.min, pos2(place.fold - 2.0 * place.scale, place.top + 848.0 * place.scale)), Rect::from_min_max(pos2(place.fold + 2.0 * place.scale, window.min.y), pos2(window.max.x, place.top + 848.0 * place.scale))];
                painter.rect_filled(sides[half], 0.0, PAPER.gamma_multiply(0.45));
            }
            painter.text(place.at(half, LEFT, TITLE.0), Align2::LEFT_CENTER, name, font(TITLE.1, title_font()), INK);
            painter.text(place.at(half, LEFT + 4.0, SUBTITLE.0), Align2::LEFT_CENTER, subtitle, font(SUBTITLE.1, text_font()), PALE_INK);
            let button = place.rect(half, PLAY);
            // The whole picture above belongs to the button
            let scene = Rect::from_min_max(pos2(if half == 0 { window.min.x } else { place.fold }, window.min.y), pos2(if half == 0 { place.fold } else { window.max.x }, button.max.y));
            if is_free {
                let answer = ui.interact(scene, Id::unique(("game", half)), Sense::CLICK);
                if answer.hovered() && moves {
                    self.choose(half);
                }
                clicked = clicked.or(answer.clicked().then_some(half));
            }
            let is_filled = self.game == half;
            let round = 12.0 * place.scale;
            let color = if is_filled {
                painter.rect_filled(button, round, RED);
                Color32::WHITE
            } else {
                painter.rect_stroke(button, round, Stroke::new(3.6 * place.scale, INK), StrokeKind::Inside);
                INK
            };
            if is_filled && self.chosen < GAMES {
                painter.rect_stroke(button.expand(6.0 * place.scale), round * 1.5, Stroke::new(3.0 * place.scale, RED), StrokeKind::Inside);
            }
            let (label, size) = match () {
                () if self.starts == Some(title) => (say!("Hazırlanıyor…", "One moment…" | "Moment …"), 34.0),
                () if self.has_rom[half] => (say!("Oyna", "Play" | "Spielen"), 44.0),
                () => (entry(5), 30.0),
            };
            painter.text(button.center(), Align2::CENTER_CENTER, label, font(size, bold_font()), color);
        }
        for n in GAMES..ALL {
            let (half, column) = ((n - GAMES) / 3, (n - GAMES) % 3);
            let is_chosen = self.chosen == n;
            let at = place.at(half, LEFT + 3.0 + column as f32 * COLUMN, ENTRIES.0);
            let family = if is_chosen { bold_font() } else { text_font() };
            let shown = painter.text(at, Align2::LEFT_CENTER, entry(n), font(ENTRIES.1, family), if is_chosen { RED } else { INK });
            if is_chosen {
                let line = Rect::from_min_size(shown.left_bottom(), vec2(shown.width(), 4.0 * place.scale));
                painter.rect_filled(line, 0.0, RED);
            }
            if is_free {
                // Large enough for a finger
                let room = Rect::from_min_max(place.at(half, LEFT - 26.0 + column as f32 * COLUMN, 1040.0), place.at(half, LEFT - 26.0 + (column + 1) as f32 * COLUMN, 1135.0));
                let answer = ui.interact(room, Id::unique(("entry", n)), Sense::CLICK);
                if answer.hovered() && moves {
                    self.choose(n);
                }
                clicked = clicked.or(answer.clicked().then_some(n));
            }
        }
        // A long one does not fit in there, see below
        if let Some(message) = self.message.as_ref().filter(|message| is_short(message)) {
            painter.text(place.at(0, LEFT + 3.0, MESSAGE), Align2::LEFT_CENTER, message, font(30.0, bold_font()), RED);
        }
        if let Some(n) = clicked {
            self.accept(n);
            context.request_repaint();
        }
        if let Some(sheet) = self.sheet.filter(|_| !is_covered) {
            self.show_sheet(ui, sheet);
        }
    }

    fn show_sheet(&mut self, ui : &mut Ui, sheet : Sheet) {
        let room = ui.ctx().content_rect().size() * 0.9;
        let content = |ui : &mut Ui| {
            ui.set_max_size(vec2(room.x.min(680.0), room.y));
            ScrollArea::vertical().show(ui, |ui| match sheet {
                Sheet::Saves => self.show_saves(ui),
                Sheet::Help => show_help(ui),
                Sheet::Message => _ = ui.label(self.message.as_deref().unwrap_or_default()),
            });
            ui.separator();
            !ui.button(say!("Kapat", "Close" | "Schließen")).clicked()
        };
        let frame = Frame::popup(ui.style()).inner_margin(16);
        if !Modal::new(Id::unique("sheet")).frame(frame).show(ui.ctx(), content).inner {
            self.back();
            ui.ctx().request_repaint();
        }
    }

    /// Everything about the files of a game.
    fn show_saves(&mut self, ui : &mut Ui) {
        ui.heading(entry(4));
        for (n, title) in TITLES.into_iter().enumerate() {
            ui.separator();
            ui.label(RichText::new(title.full_name()).strong());
            if !self.has_rom[n] {
                ui.weak(say!("Henüz ROM yok.", "There is no ROM yet." | "Noch keine ROM vorhanden."));
                continue;
            }
            ui.weak(match self.has_save[n] {
                true => say!("Bir kayıt var.", "There is a saved game." | "Ein Spielstand ist vorhanden."),
                false => say!("Henüz kayıt yok.", "There is no saved game yet." | "Noch kein Spielstand vorhanden."),
            });
            ui.horizontal_wrapped(|ui| {
                let mut button = |text : String, wish : Wish| {
                    if ui.button(text).clicked() {
                        self.choice = Some(Choice::Files(wish));
                        self.sheet = None;
                    }
                };
                button(say!("Kaydı içeri al", "Import a saved game" | "Spielstand importieren"), Wish::Import(title));
                if self.has_save[n] {
                    button(say!("Kaydı dışarı ver", "Export the saved game" | "Spielstand exportieren"), Wish::Export(title));
                }
                button(say!("Yama ekle (.bps, .ips)", "Add a patch (.bps, .ips)" | "Patch hinzufügen (.bps, .ips)"), Wish::Patch(title));
                button(say!("Başka ROM seç", "Choose another ROM" | "Andere ROM wählen"), Wish::Rom);
            });
        }
        if !cfg!(target_os = "android") {
            ui.separator();
            if ui.button(say!("Klasörü aç", "Open the folder" | "Ordner öffnen")).clicked() {
                self.choice = Some(Choice::Folder);
            }
        }
    }
}

fn show_help(ui : &mut Ui) {
    ui.heading(entry(6));
    let lines = [
        say!("Her oyun için kendi oyununun ROM'u gerekiyor: Avrupa sürümü, .nds ya da .zip (Hotel Dusk: AWIP, Last Window: YLUP).",
            "For each game you need the ROM of your own European copy, as an .nds or .zip file. The game codes are AWIP for Hotel Dusk and YLUP for Last Window." | "Für jedes Spiel brauchst du die ROM deiner eigenen europäischen Fassung, als .nds- oder .zip-Datei. Die Kürzel sind AWIP für Hotel Dusk und YLUP für Last Window."),
        say!("Oyun kalemle oynanır: sağ sayfada fareyle ya da parmakla. Sol sayfada yürürsün: yukarı çekmek ileri gitmek, yana çekmek bakınmaktır. Oyunda menüyü F1, telefonda Menü düğmesi, gamepad'de Start ve Select birlikte açar.",
            "You play on the right page, with the mouse or your finger. Drag on the left page to walk: up is forward, and to the side you look around. To open the menu in a game, press F1, touch \"Menu\" on a phone or tablet, or press Start and Select together on a gamepad." | "Du spielst mit der Maus oder dem Finger auf der rechten Seite. Auf der linken Seite läufst du: Ziehe nach oben für vorwärts und zur Seite, um dich umzusehen. Das Menü im Spiel öffnest du mit F1, auf Handy und Tablet mit dem Knopf „Menü“ und am Gamepad mit Start und Select zusammen."),
        say!("Bulmacada takılırsan menüde \"Bulmacayı atla\" var.", "If you get stuck on a puzzle, you can skip it from the menu." | "Wenn du bei einem Rätsel nicht weiterkommst, kannst du es im Menü überspringen."),
        say!("Resmi olmayan bir hayran projesi. ygtefemir'in Hotel Dusk Recompiled projesine dayanır. Sürüm {}", "An unofficial fan project, based on Hotel Dusk Recompiled by ygtefemir. Version {}" | "Dies ist ein inoffizielles Fanprojekt. Es baut auf Hotel Dusk Recompiled von ygtefemir auf. Version {}", env!("CARGO_PKG_VERSION")),
    ];
    for line in lines {
        ui.add_space(6.0);
        ui.label(line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn front(has_rom : [bool; 2]) -> Front {
        Front { picture : None, has_rom, has_save : [false; 2], chosen : 0, game : 0, sheet : None, message : None, starts : None, choice : None }
    }

    /// Both titles and the whole menu are inside of windows of any usual shape, and
    /// nothing below the picture stays empty.
    #[test]
    fn fits_into_windows() {
        for (width, height) in [(1280.0, 800.0), (1920.0, 1080.0), (900.0, 600.0), (2400.0, 1080.0), (3440.0, 1440.0), (1024.0, 768.0), (450.0, 256.0)] {
            let window = Rect::from_min_size(Pos2::ZERO, vec2(width, height));
            let place = Place::new(window);
            let corners = [place.at(0, LEFT - 26.0, 800.0), place.at(1, LEFT + 3.0 * COLUMN - 26.0, PICTURE[1])];
            assert!(corners.iter().all(|corner| window.expand(0.01).contains(*corner)), "{width}x{height} {corners:?}");
            let picture = PICTURE[0] * place.scale;
            assert!(picture >= width - 0.01, "{width}x{height}");
        }
    }

    /// The keys reach everything, and stay inside.
    #[test]
    fn keys() {
        use Key::*;
        let mut front = front([true, true]);
        let mut go = |keys : &[Key]| {
            keys.iter().for_each(|key| front.key(*key));
            (front.chosen, front.game)
        };
        assert_eq!(go(&[Left]), (0, 0));
        assert_eq!(go(&[Down, Right, Right]), (4, 0));
        assert_eq!(go(&[Right]), (5, 0));
        assert_eq!(go(&[Right, Right, Right, Down]), (7, 0));
        assert_eq!(go(&[Up, Up]), (1, 1));
        assert_eq!(go(&[Down, Left, Left, Left, Left]), (2, 1));
        assert_eq!(go(&[Up]), (0, 0));
    }

    /// A game without its ROM asks for it.
    #[test]
    fn choices() {
        let mut front = front([true, false]);
        front.key(Key::Accept);
        assert_eq!(front.choice(), Some(Choice::Play(Title::HotelDusk)));
        assert_eq!(front.choice(), None);
        front.key(Key::Right);
        front.key(Key::Accept);
        assert_eq!(front.choice(), Some(Choice::Files(Wish::Rom)));
        front.accept(6);
        assert!(front.has_sheet() && front.choice().is_none());
        front.key(Key::Left);
        assert_eq!(front.chosen, 6);
        assert!(front.back() && !front.back());
        // Nothing else while a game starts
        front.starts = Some(Title::HotelDusk);
        front.key(Key::Accept);
        assert_eq!(front.choice(), None);
    }

    /// A click on each place does what stands there, and one on a picture starts its game.
    #[test]
    fn clicks() {
        use egui::{Event, Modifiers, PointerButton, RawInput};
        let click = |x : f32, y : f32| {
            let (context, mut front) = (Context::default(), front([true, true]));
            let mut look = |events : Vec<Event>| {
                let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0)));
                let input = RawInput { events, screen_rect, max_texture_side : Some(4096), ..RawInput::default() };
                context.run_ui(input, |ui| front.show(ui, false)).drop_without_applying_deltas();
            };
            let pos = pos2(x, y);
            let button = |pressed| Event::PointerButton { pos, button : PointerButton::Primary, pressed, modifiers : Modifiers::NONE };
            (0..3).for_each(|_| look(vec![]));
            look(vec![Event::PointerMoved(pos)]);
            look(vec![button(true)]);
            look(vec![button(false)]);
            (front.choice(), front.sheet.is_some())
        };
        assert_eq!(click(520.0, 620.0), (Some(Choice::Play(Title::HotelDusk)), false));
        assert_eq!(click(900.0, 200.0), (Some(Choice::Play(Title::LastWindow)), false));
        assert_eq!(click(100.0, 724.0), (Some(Choice::Settings), false));
        assert_eq!(click(300.0, 724.0), (Some(Choice::Controls), false));
        assert_eq!(click(500.0, 724.0), (None, true));
        assert_eq!(click(1140.0, 724.0), (Some(Choice::Quit), false));
        assert_eq!(click(100.0, 670.0), (None, false));
    }

    /// The picture is a part of the program and has the size that the places are for.
    #[test]
    fn picture() {
        assert_eq!(load().resolution().map(|side| side as f32), PICTURE);
    }
}
