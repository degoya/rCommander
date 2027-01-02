//! The window of a [`Harness`] with its widgets' states, for what a widget does with a key on its
//! own (RC-130-109): the key goes through the drawn window first, its answers come to the app, and
//! then the key itself - captured or not - as the window's subscription sends it.

use std::time::Instant;

use iced::{
    Event, Font, Pixels, Point, Rectangle, Size,
    advanced::{
        clipboard,
        renderer::Headless,
        widget::{
            Id,
            operation::{self, Operation},
        },
    },
    event::Status,
    keyboard::{
        self, Key, Modifiers,
        key::{Named, NativeCode, Physical},
    },
    mouse, window,
};
use iced_runtime::user_interface::{Cache, UserInterface};
use rc_engine::Chord;
use rcubes::access;

use super::Harness;
use crate::{
    app::{Message, cmdline},
    keymap,
};

const SIZE: Size = Size::new(1200.0, 800.0);

pub struct Window {
    renderer: iced::Renderer,
    cache: Option<Cache>,
    id: window::Id,
    pointer: mouse::Cursor,
}

impl Window {
    pub async fn new() -> Self {
        let renderer =
            <iced::Renderer as Headless>::new(Font::DEFAULT, Pixels(16.0), Some("tiny-skia"));
        Self {
            renderer: renderer.await.expect("the software renderer"),
            cache: Some(Cache::new()),
            id: window::Id::unique(),
            pointer: mouse::Cursor::Unavailable,
        }
    }

    /// `key` pressed with `modifiers`.
    pub fn key(key: &Key, modifiers: Modifiers) -> Event {
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key.clone(),
            physical_key: Physical::Unidentified(NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers,
            text: None,
            repeat: false,
        })
    }

    /// `key` pressed with `modifiers` in the window as `harness` shows it.
    pub async fn press(&mut self, harness: &mut Harness, key: Key, modifiers: Modifiers) {
        let captured = self.deliver(harness, Self::key(&key, modifiers)).await;
        let physical = Physical::Unidentified(NativeCode::Unidentified);
        if let Some(chord) = keymap::pressed(&key, &key, physical, modifiers) {
            let message = if captured {
                Message::KeyCaptured(chord)
            } else {
                Message::Key(chord)
            };
            harness.send(message).await;
        }
    }

    /// The keys `chord`, written as the keymap writes them (`Shift+F10`, `a`), in the window as
    /// `harness` shows it.
    pub async fn keys(&mut self, harness: &mut Harness, chord: &str) {
        let (event, chord) = Self::event(chord);
        let message = if self.deliver(harness, event).await {
            Message::KeyCaptured(chord)
        } else {
            Message::Key(chord)
        };
        harness.send(message).await;
    }

    /// The keypad's key `named` with Num Lock on under Linux: it writes `written`, and iced calls
    /// it by its name all the same.
    pub async fn keypad(&mut self, harness: &mut Harness, named: Named, written: &str) {
        let modifiers = Modifiers::empty();
        let mut event = Self::key(&Key::Named(named), modifiers);
        let on_it = Key::Character(written.into());
        if let Event::Keyboard(keyboard::Event::KeyPressed {
            modified_key, text, ..
        }) = &mut event
        {
            modified_key.clone_from(&on_it);
            *text = Some(written.into());
        }
        let captured = self.deliver(harness, event).await;
        let physical = Physical::Unidentified(NativeCode::Unidentified);
        let chord = keymap::pressed(&Key::Named(named), &on_it, physical, modifiers);
        let chord = chord.expect("a chord");
        let message = if captured {
            Message::KeyCaptured(chord)
        } else {
            cmdline::key_message(chord, Some(written))
        };
        harness.send(message).await;
    }

    /// The event of the keys `chord`, and what the program hears of it.
    fn event(chord: &str) -> (Event, Chord) {
        let (held, last) = chord.rsplit_once('+').unwrap_or(("", chord));
        let modifiers = held
            .split('+')
            .fold(Modifiers::empty(), |all, one| match one {
                "Ctrl" => all | Modifiers::CTRL,
                "Alt" => all | Modifiers::ALT,
                "Shift" => all | Modifiers::SHIFT,
                _ => all,
            });
        let named = match last {
            "ArrowUp" => Named::ArrowUp,
            "ArrowDown" => Named::ArrowDown,
            "Home" => Named::Home,
            "End" => Named::End,
            "Enter" => Named::Enter,
            "Space" => Named::Space,
            "Escape" => Named::Escape,
            "Backspace" => Named::Backspace,
            "Delete" => Named::Delete,
            "ContextMenu" => Named::ContextMenu,
            "F1" => Named::F1,
            "F2" => Named::F2,
            "F10" => Named::F10,
            letter => {
                assert_eq!(letter.chars().count(), 1, "{letter} is not in this list");
                let mut event = Self::key(&Key::Character(letter.to_lowercase().into()), modifiers);
                if let Event::Keyboard(keyboard::Event::KeyPressed { text, .. }) = &mut event {
                    let writes = !modifiers.control() && !modifiers.alt();
                    *text = writes.then(|| letter.into());
                }
                return (event, super::chord(chord));
            }
        };
        (
            Self::key(&Key::Named(named), modifiers),
            super::chord(chord),
        )
    }

    /// The pointer goes to `at`.
    pub async fn point(&mut self, harness: &mut Harness, at: Point) {
        self.pointer = mouse::Cursor::Available(at);
        let moved = mouse::Event::CursorMoved { position: at };
        self.deliver(harness, Event::Mouse(moved)).await;
    }

    /// The left button goes `down` or up at `at`.
    pub async fn button(&mut self, harness: &mut Harness, at: Point, down: bool) {
        self.point(harness, at).await;
        let event = if down {
            mouse::Event::ButtonPressed(mouse::Button::Left)
        } else {
            mouse::Event::ButtonReleased(mouse::Button::Left)
        };
        self.deliver(harness, Event::Mouse(event)).await;
    }

    /// The mouse does `event` at `at`; whether a widget took it.
    pub async fn mouse(&mut self, harness: &mut Harness, at: Point, event: mouse::Event) -> bool {
        self.point(harness, at).await;
        self.deliver(harness, Event::Mouse(event)).await
    }

    /// The place of the first thing called `label` at or behind `from`.
    pub async fn place(&mut self, harness: &mut Harness, label: &str, from: f32) -> Rectangle {
        let nodes = self.nodes(harness).await;
        let mut of = nodes.iter().filter(|node| node.info.label == label);
        let found = of.find(|node| node.bounds.x >= from);
        found.unwrap_or_else(|| panic!("no {label}")).bounds
    }

    /// Where the container or the list with `id` is.
    pub fn bounds(&mut self, harness: &Harness, id: Id) -> Option<Rectangle> {
        let cache = self.cache.take().unwrap_or_default();
        let view = harness.app.window_root(self.id);
        let mut shown = UserInterface::build(view, SIZE, cache, &mut self.renderer);
        let mut find = crate::theme::bounds::find(id);
        shown.operate(&self.renderer, &mut operation::black_box(&mut find));
        self.cache = Some(shown.into_cache());
        match find.finish() {
            operation::Outcome::Some(found) => found,
            _ => None,
        }
    }

    /// What the window tells a screen reader, each with its place.
    pub async fn nodes(&mut self, harness: &mut Harness) -> Vec<access::Node> {
        let cache = self.cache.take().unwrap_or_default();
        let view = harness.app.window_root(self.id);
        let mut shown = UserInterface::build(view, SIZE, cache, &mut self.renderer);
        let mut tree = access::tree();
        shown.operate(&self.renderer, &mut operation::black_box(&mut tree));
        self.cache = Some(shown.into_cache());
        match tree.finish() {
            operation::Outcome::Some(nodes) => nodes,
            _ => Vec::new(),
        }
    }

    /// The keyboard goes to the field `id`, as the program's own task sends it there.
    pub fn focus(&mut self, harness: &Harness, id: &'static str) {
        self.operate(harness, &mut operation::focusable::focus::<()>(Id::new(id)));
    }

    /// `operation` over the window as `harness` shows it, as the program's own task runs it.
    pub fn operate(&mut self, harness: &Harness, operation: &mut dyn Operation<()>) {
        let cache = self.cache.take().unwrap_or_default();
        let view = harness.app.window_root(self.id);
        let mut shown = UserInterface::build(view, SIZE, cache, &mut self.renderer);
        shown.operate(&self.renderer, &mut operation::black_box(operation));
        self.cache = Some(shown.into_cache());
    }

    /// `text` typed as one key.
    pub async fn write(&mut self, harness: &mut Harness, text: &str) {
        let mut key = Self::key(&Key::Character(text.into()), Modifiers::empty());
        if let Event::Keyboard(keyboard::Event::KeyPressed { text: typed, .. }) = &mut key {
            *typed = Some(text.into());
        }
        self.deliver(harness, key).await;
    }

    /// What the widgets answer to the keys `chord`; nothing reaches the app.
    pub async fn answers(&mut self, harness: &Harness, chord: &str) -> Vec<Message> {
        self.shown(harness, Self::event(chord).0).1
    }

    /// `event` in the window; its answers reach the app. Whether a widget took it.
    async fn deliver(&mut self, harness: &mut Harness, event: Event) -> bool {
        let (captured, messages) = self.shown(harness, event);
        for message in messages {
            harness.send(message).await;
        }
        captured
    }

    /// `event` in the window as `harness` shows it: whether a widget took it, and its answers.
    fn shown(&mut self, harness: &Harness, event: Event) -> (bool, Vec<Message>) {
        let mut messages = Vec::new();
        let cache = self.cache.take().unwrap_or_default();
        let view = harness.app.window_root(self.id);
        let mut shown = UserInterface::build(view, SIZE, cache, &mut self.renderer);
        let redraw = Event::Window(window::Event::RedrawRequested(Instant::now()));
        let mut take = |event| {
            let (_, statuses) = shown.update(
                &[event],
                self.pointer,
                &mut self.renderer,
                &mut clipboard::Null,
                &mut messages,
            );
            statuses.contains(&Status::Captured)
        };
        take(redraw);
        let captured = take(event);
        self.cache = Some(shown.into_cache());
        (captured, messages)
    }
}
