//! The settings' pages laid out by the software renderer in every language (RC-120-71): no text
//! leaves the page at the smallest window, and how high each tab is. Each language is a test of
//! its own, as the language is chosen once per process. `RC_SETTINGS_PICTURES=<dir>` also writes a
//! picture of every tab.

use std::{path::Path, time::Instant};

use iced::{
    Color, Element, Event, Font, Pixels, Rectangle, Size, Vector,
    advanced::{
        Layout, Shell, clipboard, layout, mouse,
        renderer::{Headless, Style},
        widget::{Id, Operation, Tree, operation::Scrollable},
    },
    window,
};

use super::tabs::{self, Tab};
use crate::{
    app::{
        Message,
        field_walk::ring_settings_tests::{settings_open, settings_window},
        settings::{Page, SettingsMessage},
        update_ui::UpdateMsg,
    },
    locale, theme,
};

/// The window as it opens, and the smallest it goes (`DialogWindow::Settings`).
const OPENS: Size = Size::new(900.0, 640.0);
const SMALLEST: Size = Size::new(640.0, 440.0);
/// The page list's width with its padding, and the height a strip of several lines could reach.
const LIST: f32 = 190.0;
const TOP: f32 = 140.0;
/// The window's padding at the right, with half a pixel of rounding.
const EDGE: f32 = theme::layout::DIALOG_PADDING - 0.5;

#[derive(Default)]
struct Measure {
    texts: Vec<(String, Rectangle)>,
    /// The content's and the area's height of the page's scrolling area.
    area: Option<(f32, f32)>,
}

impl Operation for Measure {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn text(&mut self, _id: Option<&Id>, bounds: Rectangle, text: &str) {
        self.texts.push((text.to_owned(), bounds));
    }

    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        _translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        self.area.get_or_insert((content.height, bounds.height));
    }
}

async fn drawn(mut element: Element<'_, Message>, size: Size, picture: Option<&Path>) -> Measure {
    let mut renderer =
        <iced::Renderer as Headless>::new(Font::DEFAULT, Pixels(13.0), Some("tiny-skia"))
            .await
            .expect("the software renderer");
    let mut tree = Tree::new(element.as_widget());
    let limits = layout::Limits::new(Size::ZERO, size);
    let node = element
        .as_widget_mut()
        .layout(&mut tree, &renderer, &limits);
    let mut measure = Measure::default();
    element
        .as_widget_mut()
        .operate(&mut tree, Layout::new(&node), &renderer, &mut measure);
    if let Some(path) = picture {
        let tokens = theme::tokens(false);
        // The first redraw tells each control its state; without it all look disabled.
        let mut messages = Vec::new();
        element.as_widget_mut().update(
            &mut tree,
            &Event::Window(window::Event::RedrawRequested(Instant::now())),
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &renderer,
            &mut clipboard::Null,
            &mut Shell::new(&mut messages),
            &Rectangle::with_size(size),
        );
        element.as_widget().draw(
            &tree,
            &mut renderer,
            &iced::Theme::Light,
            &Style {
                text_color: tokens.text,
            },
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &Rectangle::with_size(size),
        );
        let (width, height) = (size.width as u32, size.height as u32);
        let pixels = renderer.screenshot(Size::new(width, height), 1.0, Color::WHITE);
        image::save_buffer(path, &pixels, width, height, image::ColorType::Rgba8)
            .expect("the picture");
    }
    measure
}

/// In how many lines the tabs of `page` stand.
fn strip_lines(measure: &Measure, page: Page) -> usize {
    let titles: Vec<&str> = tabs::of(page).into_iter().map(tabs::title).collect();
    // The page list at the left can hold a page of the same name.
    let mut lines: Vec<i32> = measure
        .texts
        .iter()
        .filter(|(text, bounds)| {
            titles.contains(&text.as_str()) && bounds.x > LIST && bounds.y < TOP
        })
        .map(|(_, bounds)| bounds.y as i32)
        .collect();
    lines.sort_unstable();
    lines.dedup();
    lines.len()
}

async fn every_tab_holds_its_texts(language: &str) {
    locale::choose_setting(language);
    let pictures = std::env::var_os("RC_SETTINGS_PICTURES");
    if pictures.is_some() {
        for font in [
            theme::icon::FONT_BYTES,
            theme::symbols::FONT_BYTES,
            rcubes::icon::FONT,
        ] {
            iced_graphics::text::font_system()
                .write()
                .expect("the fonts")
                .load_font(std::borrow::Cow::Borrowed(font));
        }
    }
    let (root, mut harness) = settings_open().await;
    // The Updates page with an install at its longest sentence (RC-130-89).
    let engine = harness.app.engine().clone();
    engine.pretend_update_handed(root.path().join("data"));
    let status = UpdateMsg::Status(Box::new(engine.update_status().await));
    harness.send(Message::Update(status)).await;
    let mut outside = Vec::new();
    for page in Page::ALL {
        harness
            .send(Message::Settings(SettingsMessage::Page(page)))
            .await;
        let shown: Vec<Option<Tab>> = match tabs::of(page) {
            tabs if tabs.is_empty() => vec![None],
            tabs => tabs.into_iter().map(Some).collect(),
        };
        for tab in shown {
            if let Some(tab) = tab {
                harness
                    .send(Message::Settings(SettingsMessage::Tab(tab)))
                    .await;
            }
            let name = tab.map_or("-", tabs::name);
            for size in [OPENS, SMALLEST] {
                let picture = pictures
                    .as_ref()
                    .filter(|_| size == OPENS)
                    .map(|dir| Path::new(dir).join(format!("{language}-{page:?}-{name}.png")));
                let measure = drawn(settings_window(&harness), size, picture.as_deref()).await;
                if size == OPENS {
                    let lines = strip_lines(&measure, page);
                    // Six tabs may need a second line in a wide font, and Programs' four long names.
                    let two = tabs::of(page).len() > 4 || page == Page::Programs;
                    let most = if two { 2 } else { 1 };
                    assert!(
                        lines <= most,
                        "{page:?} {name}: the tabs stand in {lines} lines"
                    );
                }
                for (text, bounds) in &measure.texts {
                    if bounds.x < 0.0 || bounds.x + bounds.width > size.width - EDGE {
                        outside.push(format!("{page:?} {name} {size:?}: {text} {bounds:?}"));
                    }
                }
                if let Some((content, area)) = measure.area {
                    println!(
                        "HEIGHT {language} {}x{} {page:?} {name} {content:.0} {area:.0} {:.1}",
                        size.width,
                        size.height,
                        content / area
                    );
                }
            }
        }
    }
    assert!(outside.is_empty(), "{}", outside.join("\n"));
}

#[tokio::test]
async fn english_stays_on_the_page() {
    every_tab_holds_its_texts("en").await;
}

#[tokio::test]
async fn german_stays_on_the_page() {
    every_tab_holds_its_texts("de").await;
}

#[tokio::test]
async fn french_stays_on_the_page() {
    every_tab_holds_its_texts("fr").await;
}

#[tokio::test]
async fn spanish_stays_on_the_page() {
    every_tab_holds_its_texts("es").await;
}
