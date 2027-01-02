//! The window as a person sees it, to compare before and after a change of the interface dot for
//! dot (RC-130-109): the panels, the dialogs over them and every tab of the settings, drawn
//! without a screen in each theme, language and text size, and each control under the pointer,
//! pressed and with the keyboard.
//!
//! `RC_PICTURES=<folder>` writes the pictures, `RC_PICTURES_ONLY=<text>` only those of the scenes
//! whose name holds the text, `RC_PICTURES_SHARE=2/6` only the second of six shares of them, each
//! with a `TMPDIR` of its own, whose path is in the pictures. Two runs over the same source write
//! the same files, but for the times in the properties of a file, so `diff -rq` of two folders
//! names what a change touched. With `RC_PICTURES_TIME` as well it writes nothing and prints how
//! long a picture of each scene takes. Without a variable one scene is drawn, twice.

use std::{borrow::Cow, fs, path::PathBuf, time::Instant};

use iced::{
    Element, Event, Font, Pixels, Point, Rectangle, Size,
    advanced::{
        clipboard,
        renderer::{Headless, Style},
        widget::{Id, Operation, operation::Focusable},
    },
    keyboard::{Key, Modifiers, key::Named},
    mouse::{self, Button},
    window,
};
use iced_runtime::user_interface::{Cache, UserInterface};
use rc_engine::settings::themes::{self, ThemesState};

use fixture::{SCENES, folders, opened, settings_tabs};

use crate::app::{
    Message,
    context_menu::ContextMessage,
    harness::{Harness, Window},
    palette::{PaletteMsg, menu_bar::MenuBarMsg},
    settings::{self, SettingsMessage},
};
use crate::{locale, theme};

#[path = "pictures_fixture.rs"]
mod fixture;

/// The dots of the main window, whatever the text size.
const WINDOW: Size<u32> = Size::new(1200, 800);
/// What is kept of the window round one control, and how far round it.
const PART: Size<u32> = Size::new(400, 110);
const ROUND: f32 = 12.0;
/// Red, green, blue and opacity.
const BYTES: usize = 4;

/// The place of every stop of the focus ring; `focus` gives the keyboard to that one.
#[derive(Default)]
struct Stops {
    places: Vec<Rectangle>,
    focus: Option<usize>,
}

impl Operation for Stops {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn focusable(&mut self, _id: Option<&Id>, bounds: Rectangle, state: &mut dyn Focusable) {
        match self.focus {
            Some(at) if at == self.places.len() => state.focus(),
            Some(_) => state.unfocus(),
            None => {}
        }
        self.places.push(bounds);
    }
}

/// What the pointer and the keyboard do in a picture.
#[derive(Clone, Copy)]
enum Hand {
    Away,
    Over(Point),
    Pressing(Point),
    /// The keyboard at the stop of this number.
    Focus(usize),
}

/// The software renderer with the program's own fonts.
struct Painter {
    renderer: iced::Renderer,
    out: Option<PathBuf>,
    /// Pressed in each picture first, for what a widget keeps to itself: an open submenu.
    keys: &'static [Named],
}

impl Painter {
    async fn new() -> Self {
        for font in [
            theme::icon::FONT_BYTES,
            theme::symbols::FONT_BYTES,
            rcubes::icon::FONT,
        ] {
            iced_graphics::text::font_system()
                .write()
                .expect("the fonts")
                .load_font(Cow::Borrowed(font));
        }
        let renderer =
            <iced::Renderer as Headless>::new(Font::DEFAULT, Pixels(16.0), Some("tiny-skia"));
        let out = std::env::var_os("RC_PICTURES").map(PathBuf::from);
        if let Some(out) = &out {
            fs::create_dir_all(out).expect("the pictures' folder");
        }
        Self {
            renderer: renderer.await.expect("the software renderer"),
            out,
            keys: &[],
        }
    }

    /// Lets the parts of the window tell the program their places, as its first frames do: a list
    /// knows only then how many rows it shows.
    async fn settle(&mut self, harness: &mut Harness, scale: f32) {
        for _ in 0..3 {
            let mut messages = Vec::new();
            let (view, size) = (shown_in(harness), points(scale));
            let mut shown = UserInterface::build(view, size, Cache::new(), &mut self.renderer);
            for _ in 0..2 {
                shown.update(
                    &[Event::Window(
                        window::Event::RedrawRequested(Instant::now()),
                    )],
                    mouse::Cursor::Unavailable,
                    &mut self.renderer,
                    &mut clipboard::Null,
                    &mut messages,
                );
            }
            drop(shown);
            for message in messages {
                harness.send(message).await;
            }
        }
    }

    /// The main window of `harness` with `hand` in it: its dots and the places of its stops.
    fn draw(&mut self, harness: &Harness, scale: f32, hand: Hand) -> (Vec<u8>, Vec<Rectangle>) {
        let tokens = theme::tokens(harness.app.dark);
        let (view, size) = (shown_in(harness), points(scale));
        let mut shown = UserInterface::build(view, size, Cache::new(), &mut self.renderer);
        let at = match hand {
            Hand::Over(at) | Hand::Pressing(at) => mouse::Cursor::Available(at),
            Hand::Away | Hand::Focus(_) => mouse::Cursor::Unavailable,
        };
        let mut stops = Stops {
            focus: match hand {
                Hand::Focus(at) => Some(at),
                _ => None,
            },
            ..Stops::default()
        };
        shown.operate(&self.renderer, &mut stops);
        let redraw = || Event::Window(window::Event::RedrawRequested(Instant::now()));
        let mut events = vec![redraw()];
        for key in self.keys {
            events.push(Window::key(&Key::Named(*key), Modifiers::empty()));
            events.push(redraw());
        }
        if let Some(position) = at.position() {
            events.push(Event::Mouse(mouse::Event::CursorMoved { position }));
        }
        if matches!(hand, Hand::Pressing(_)) {
            let down = mouse::Event::ButtonPressed(Button::Left);
            events.push(Event::Mouse(down));
        }
        events.push(redraw());
        // What a click asks of the program stays undone: the picture is of the press itself.
        let mut unsent = Vec::new();
        for event in events {
            shown.update(
                &[event],
                at,
                &mut self.renderer,
                &mut clipboard::Null,
                &mut unsent,
            );
        }
        let style = Style {
            text_color: tokens.text,
        };
        shown.draw(&mut self.renderer, &theme::iced_theme(tokens), &style, at);
        let dots = self.renderer.screenshot(WINDOW, scale, tokens.window);
        (dots, stops.places)
    }

    fn save(&self, name: &str, dots: &[u8], size: Size<u32>) {
        let Some(out) = &self.out else {
            return;
        };
        let path = out.join(format!("{name}.png"));
        let colour = image::ColorType::Rgba8;
        image::save_buffer(path, dots, size.width, size.height, colour).expect("the picture");
    }

    /// The window at rest in the theme in force.
    async fn whole(&mut self, harness: &mut Harness, name: &str, scale: f32) {
        self.settle(harness, scale).await;
        let (dots, _) = self.draw(harness, scale, Hand::Away);
        self.save(name, &dots, WINDOW);
    }

    /// How long a picture of the window takes, the median of many: laid out, drawn and read back.
    fn time(&mut self, harness: &Harness, scene: &str) {
        let mut took: Vec<_> = (0..101)
            .map(|_| {
                let start = Instant::now();
                self.draw(harness, 1.0, Hand::Away);
                start.elapsed()
            })
            .collect();
        took.sort();
        println!("{scene}: {:?} (from {:?})", took[took.len() / 2], took[0]);
    }

    /// Every stop in one picture, a line each: under the pointer, pressed, with the keyboard.
    fn controls(&mut self, harness: &Harness, name: &str) {
        let (_, places) = self.draw(harness, 1.0, Hand::Away);
        let window = Rectangle::with_size(Size::new(WINDOW.width as f32, WINDOW.height as f32));
        let seen = places
            .iter()
            .enumerate()
            .filter(|(_, place)| window.contains(place.center()));
        let mut lines: Vec<u8> = Vec::new();
        for (number, place) in seen {
            let at = place.center();
            let parts = [Hand::Over(at), Hand::Pressing(at), Hand::Focus(number)]
                .map(|hand| part(&self.draw(harness, 1.0, hand).0, place));
            let row = PART.width as usize * BYTES;
            for line in 0..PART.height as usize {
                for part in &parts {
                    lines.extend(&part[line * row..(line + 1) * row]);
                }
            }
        }
        if !lines.is_empty() {
            let width = PART.width * 3;
            let height = (lines.len() / BYTES) as u32 / width;
            self.save(name, &lines, Size::new(width, height));
        }
    }

    /// `scene` in each theme, in each text size, and its controls: all of it in English, the rest
    /// only in the usual themes.
    async fn scene(
        &mut self,
        harness: &mut Harness,
        scene: &str,
        themes: &ThemesState,
        language: &str,
    ) {
        let english = language == "en";
        for look in &themes.themes {
            let usual = look.id.starts_with("fluent-");
            if !usual && !english {
                continue;
            }
            put_on(harness, themes, look.dark, &look.id);
            let name = format!("{language}-{scene}-{}", look.id);
            self.whole(harness, &name, 1.0).await;
            if usual && english {
                self.controls(harness, &format!("{name}-controls"));
            }
            if look.id == "fluent-light" {
                for scale in [1.5, 2.25] {
                    self.whole(harness, &format!("{name}-{scale}"), scale).await;
                }
            }
        }
    }
}

/// What is on the screen: the settings, which have a window of their own, or the main window with
/// every other dialog over it.
fn shown_in(harness: &Harness) -> Element<'_, Message> {
    let tokens = theme::tokens(harness.app.dark);
    match &harness.app.settings {
        Some(dialog) => {
            let page = dialog.view(harness.app.settings_tabs, tokens);
            theme::layout::window_body(page, tokens)
        }
        None => harness.app.window_root(window::Id::unique()),
    }
}

/// The size of the window in points.
fn points(scale: f32) -> Size {
    Size::new(WINDOW.width as f32, WINDOW.height as f32) * (1.0 / scale)
}

/// The dots of a [`PART`] of the window, from just above and left of `place`.
fn part(window: &[u8], place: &Rectangle) -> Vec<u8> {
    let start = |at: f32, part: u32, whole: u32| {
        let at = (at - ROUND).max(0.0) as u32;
        at.min(whole - part) as usize
    };
    let left = start(place.x, PART.width, WINDOW.width);
    let top = start(place.y, PART.height, WINDOW.height);
    (top..top + PART.height as usize)
        .flat_map(|line| {
            let from = (line * WINDOW.width as usize + left) * BYTES;
            &window[from..from + PART.width as usize * BYTES]
        })
        .copied()
        .collect()
}

fn put_on(harness: &mut Harness, themes: &ThemesState, dark: bool, id: &str) {
    let mut state = themes.clone();
    state.chosen[usize::from(dark)] = id.to_owned();
    theme::themes::set_state(&state);
    harness.app.dark = dark;
}

/// The scenes that one of several processes draws.
struct Share {
    at: usize,
    own: usize,
    of: usize,
}

impl Share {
    /// `2/6`; everything without one.
    fn of(text: Option<&str>) -> Self {
        let (own, of) = text
            .and_then(|text| text.split_once('/'))
            .unwrap_or(("1", "1"));
        let [own, of] = [own, of].map(|part| part.parse().expect("a share such as 2/6"));
        Self { at: 0, own, of }
    }

    fn next(&mut self) -> bool {
        self.at += 1;
        self.at % self.of == self.own % self.of
    }
}

async fn everything(language: &str) {
    locale::choose_setting(language);
    let root = std::env::temp_dir().join(format!("rc-pictures-{language}"));
    let folders = folders(&root);
    let mut painter = Painter::new().await;
    let only = std::env::var("RC_PICTURES_ONLY").unwrap_or_default();
    let writes = painter.out.is_some();
    let mut share = Share::of(std::env::var("RC_PICTURES_SHARE").ok().as_deref());
    let mut wanted =
        |name: &str| name.contains(&only) && (writes || name == "main") && share.next();
    for (name, keys) in SCENES {
        if !wanted(name) {
            continue;
        }
        let (mut harness, db) = opened(&folders).await;
        painter.settle(&mut harness, 1.0).await;
        for _ in 0..5 {
            harness.press("ArrowDown").await;
        }
        if name.starts_with("menu-bar") {
            let shown = PaletteMsg::MenuBar(MenuBarMsg::Shown(true));
            harness.send(Message::Palette(shown)).await;
        }
        // Every access key underlined, as the setting `keys.underline_access_keys` has it.
        theme::mnemonic::set_always(name == "menu-bar-letters");
        // The menu of this number, by its letter in this language.
        let number = name.strip_prefix("menu-bar-");
        if let Some(menu) = number.and_then(|number| number.parse::<usize>().ok()) {
            let title = &harness.app.dialog_windows.menu_bar.menus[menu].title;
            let letter = theme::mnemonic::Label::parse(title)
                .letter
                .expect("a letter");
            let key = Key::Character(letter.to_string().into());
            let mut window = Window::new().await;
            window.press(&mut harness, key, Modifiers::ALT).await;
        }
        fixture::context(&mut harness, name).await;
        painter.keys = if name == "bar-context-sizes" {
            &[
                Named::End,
                Named::ArrowUp,
                Named::ArrowUp,
                Named::ArrowRight,
            ]
        } else {
            &[]
        };
        for key in keys {
            harness.press(key).await;
            if *key == "Ctrl+F" {
                harness.settle().await;
                fixture::tree(&mut harness, name);
            }
        }
        harness.settle().await;
        if harness.app.context_menu.is_some() {
            let list = Rectangle::new(Point::new(8.0, 90.0), Size::new(588.0, 590.0));
            let measured = ContextMessage::Measured(Some(list));
            harness.send(Message::ContextMenu(measured)).await;
        }
        let themes = themes::load(&db).await;
        if writes && std::env::var_os("RC_PICTURES_TIME").is_some() {
            painter.time(&harness, name);
        } else if writes {
            painter.scene(&mut harness, name, &themes, language).await;
        } else {
            let [first, second] = [(); 2].map(|()| painter.draw(&harness, 1.0, Hand::Away).0);
            assert!(
                first == second,
                "{language}: two pictures of the same window differ"
            );
        }
    }
    for (name, page, tab) in settings_tabs() {
        if !wanted(&name) {
            continue;
        }
        let (mut harness, db) = opened(&folders).await;
        let themes = themes::load(&db).await;
        harness.send(Message::Settings(SettingsMessage::Open)).await;
        let loaded = settings::load(harness.app.engine().clone(), db).await;
        let loaded = SettingsMessage::Loaded(loaded.map(Box::new));
        harness.send(Message::Settings(loaded)).await;
        harness
            .send(Message::Settings(SettingsMessage::Page(page)))
            .await;
        if let Some(tab) = tab {
            harness
                .send(Message::Settings(SettingsMessage::Tab(tab)))
                .await;
        }
        painter.scene(&mut harness, &name, &themes, language).await;
    }
    fs::remove_dir_all(&root).expect("the folders go again");
}

// A test for each language: it is chosen once per process.

#[tokio::test]
async fn in_english() {
    everything("en").await;
}

#[tokio::test]
async fn in_german() {
    everything("de").await;
}

#[tokio::test]
async fn in_french() {
    everything("fr").await;
}

#[tokio::test]
async fn in_spanish() {
    everything("es").await;
}
