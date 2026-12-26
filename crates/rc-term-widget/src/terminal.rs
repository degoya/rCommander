//! A terminal as the app keeps it: the session it shows and how it draws it (font, colours,
//! key bindings, the drawn frame).

use std::{
    hash::{Hash, Hasher},
    sync::Arc,
};

use alacritty_terminal::{Term, event::Event as TermUiEvent, grid::Scroll, term::ClipboardType};
use iced::{
    Font, Size, Subscription,
    futures::{Stream, StreamExt, stream},
    keyboard::{Key, Modifiers, key::Physical},
    widget::canvas::Cache,
};
use rc_term::{EventProxy, Mark, TermEvent, TermId, TermSearch, TermSession};
use tokio::sync::broadcast::error::{RecvError, TryRecvError};

use crate::{
    ColorPalette,
    bindings::BindingsLayout,
    font::TermFont,
    input::{acts_beyond_typing, paste_bytes},
    theme::Theme,
};

/// What the widget tells the app.
#[derive(Debug, Clone)]
pub enum Event {
    /// The session's screen or title changed: draw it again ([`Terminal::redraw`]).
    Redraw(TermId),
    /// Text to paste that holds a line break, which would run commands, or another control
    /// character but a tab, which would act as its key: the app asks the person first, then
    /// calls [`Terminal::paste`].
    Paste(TermId, String),
    /// A program put text on the clipboard (OSC 52), at most [`rc_term::osc::MAX_CLIPBOARD`]
    /// bytes - a longer text never comes; the app writes it when [`CopySettings::osc52`] allows,
    /// and only for the terminal it shows.
    Copy(TermId, String),
    /// Cmd+F on macOS while [`Settings::cmd_f_finds`]: the app opens its search.
    Find(TermId),
}

/// A chord the app keeps for itself: the widget neither sends it to the program nor captures
/// it. A character key, matched by the character the layout gives it without modifiers (lower
/// case), or a key named by where it sits, `[Semicolon]` - the W3C code in brackets -, matched by
/// its place whatever the layout prints on it (RC-100-48); as the app's keymap reads keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReservedKey {
    pub character: String,
    pub modifiers: Modifiers,
}

impl ReservedKey {
    /// Whether `key`, pressed on `physical` with `modifiers`, is this chord.
    #[must_use]
    pub fn matches(&self, key: &Key, physical: Physical, modifiers: Modifiers) -> bool {
        let place = self
            .character
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'));
        let same_key = match place {
            Some(code) => {
                matches!(physical, Physical::Code(pressed) if format!("{pressed:?}") == code)
            }
            None => {
                matches!(key, Key::Character(character) if character.to_lowercase() == self.character)
            }
        };
        same_key && modifiers == self.modifiers
    }
}

#[derive(Debug, Clone)]
pub struct FontSettings {
    pub size: f32,
    /// The line height, relative to the size.
    pub scale_factor: f32,
    pub font_type: Font,
}

impl Default for FontSettings {
    fn default() -> Self {
        Self {
            size: 14.0,
            scale_factor: 1.3,
            font_type: Font::MONOSPACE,
        }
    }
}

/// How the widget copies its selection and pastes besides Ctrl+Shift+C and Ctrl+Shift+V, as
/// Windows Terminal does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CopySettings {
    /// Ctrl+C copies a selection and clears it; without one it goes to the program.
    pub ctrl_c: bool,
    /// A right click copies a selection and clears it.
    pub right_click: bool,
    /// A right click that copied nothing pastes, on Windows (RC-110-28).
    pub right_click_pastes: bool,
    /// Letting go of the mouse after selecting copies the selection.
    pub on_select: bool,
    /// Ctrl+V pastes the clipboard's text; without text it goes to the program.
    pub ctrl_v: bool,
    /// A program's OSC 52 copy reaches the clipboard ([`Event::Copy`]; the app honours it).
    pub osc52: bool,
    /// With `osc52`, a program in an SSH terminal's copy too (the app tells them apart); off by
    /// default (RC-110-62).
    pub osc52_remote: bool,
    /// Shift with the mouse selects even while the program takes the mouse.
    pub shift_selects: bool,
}

impl Default for CopySettings {
    fn default() -> Self {
        Self {
            ctrl_c: true,
            right_click: true,
            right_click_pastes: true,
            on_select: false,
            ctrl_v: true,
            osc52: true,
            osc52_remote: false,
            shift_selects: true,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Settings {
    pub font: FontSettings,
    pub palette: ColorPalette,
    pub reserved: Vec<ReservedKey>,
    pub copy: CopySettings,
    /// Cmd+F asks the app to look for something ([`Event::Find`]); only the Mac has the key.
    pub cmd_f_finds: bool,
}

/// One session in a widget. Keys, pastes and mouse reports go to the session; its output comes
/// back through [`Terminal::subscription`].
pub struct Terminal {
    session: Arc<TermSession>,
    widget_id: iced::widget::Id,
    pub(crate) font: TermFont,
    pub(crate) theme: Theme,
    pub(crate) bindings: BindingsLayout,
    pub(crate) reserved: Vec<ReservedKey>,
    pub(crate) copy: CopySettings,
    pub(crate) cmd_f_finds: bool,
    /// What is looked for in the session, to mark its matches.
    search: Option<Arc<TermSearch>>,
    /// The drawn screen, until the session or the look changes.
    pub(crate) cache: Cache,
}

impl Terminal {
    #[must_use]
    pub fn new(session: Arc<TermSession>, settings: &Settings) -> Self {
        Self {
            session,
            widget_id: iced::widget::Id::unique(),
            font: TermFont::new(&settings.font),
            theme: Theme::new(&settings.palette),
            bindings: BindingsLayout::default(),
            reserved: settings.reserved.clone(),
            copy: settings.copy,
            cmd_f_finds: settings.cmd_f_finds,
            search: None,
            cache: Cache::default(),
        }
    }

    #[must_use]
    pub fn id(&self) -> TermId {
        self.session.id()
    }

    #[must_use]
    pub fn session(&self) -> &Arc<TermSession> {
        &self.session
    }

    /// The id the app focuses ([`crate::TerminalView::focus`]).
    #[must_use]
    pub fn widget_id(&self) -> &iced::widget::Id {
        &self.widget_id
    }

    /// New colours, for a light or dark look.
    pub fn set_palette(&mut self, palette: &ColorPalette) {
        self.theme = Theme::new(palette);
        self.redraw();
    }

    /// A new font; the widget fits the grid to it on its next event.
    pub fn set_font(&mut self, font: &FontSettings) {
        self.font = TermFont::new(font);
        self.redraw();
    }

    /// New ways to copy, from the app's settings.
    pub fn set_copy(&mut self, copy: CopySettings) {
        self.copy = copy;
    }

    /// The chords the app keeps from now on, and whether Cmd+F is one.
    pub fn set_reserved(&mut self, reserved: Vec<ReservedKey>, cmd_f_finds: bool) {
        self.reserved = reserved;
        self.cmd_f_finds = cmd_f_finds;
    }

    /// Marks the matches of `search`, a search in this terminal's session; `None` marks nothing.
    pub fn set_search(&mut self, search: Option<Arc<TermSearch>>) {
        self.search = search;
        self.redraw();
    }

    /// The matches in the view of `term`, this terminal's, locked by the caller.
    pub(crate) fn marks(&self, term: &Term<EventProxy>) -> Vec<Mark> {
        self.search
            .as_ref()
            .map_or_else(Vec::new, |search| search.marks(term))
    }

    /// Whether the app keeps this key press: the terminal takes no part in it. Every other one
    /// is the terminal's.
    pub(crate) fn is_reserved(&self, key: &Key, physical: Physical, modifiers: Modifiers) -> bool {
        self.reserved
            .iter()
            .any(|reserved| reserved.matches(key, physical, modifiers))
    }

    /// Draws the screen again on the next frame.
    pub fn redraw(&self) {
        self.cache.clear();
    }

    /// Pastes `text` as typed input - bracketed when the program asked for it - and shows the
    /// end of the screen. Text with a line break or a control character should have been
    /// confirmed ([`Event::Paste`]).
    pub fn paste(&self, text: &str) {
        let mode = *self.session.term().lock().mode();
        self.type_bytes(paste_bytes(text, mode));
    }

    /// Whether pasting `text` should be confirmed first: a line break, or another control
    /// character but a tab.
    #[must_use]
    pub fn asks_before_pasting(text: &str) -> bool {
        acts_beyond_typing(text)
    }

    /// Bytes for the program, then the view back at the prompt, as typing does.
    pub(crate) fn type_bytes(&self, bytes: Vec<u8>) {
        self.send(bytes);
        self.session.term().lock().scroll_display(Scroll::Bottom);
        self.redraw();
    }

    /// Bytes for the program as they are (a mouse report, a scroll by cursor keys). A session
    /// whose program has ended takes nothing; there is no one left to tell.
    pub(crate) fn send(&self, bytes: Vec<u8>) {
        let _ = self.session.write(bytes);
    }

    /// One cell, in whole pixels.
    pub(crate) fn cell(&self) -> Size<f32> {
        self.font.cell()
    }

    /// A [`Event::Redraw`] whenever the session changed, until it ends.
    pub fn subscription(&self) -> Subscription<Event> {
        Subscription::run_with(Watch(Arc::clone(&self.session)), changes)
    }
}

/// The session a subscription watches; one subscription per session.
struct Watch(Arc<TermSession>);

impl Hash for Watch {
    fn hash<H: Hasher>(&self, state: &mut H) {
        "rc-term-widget.session".hash(state);
        self.0.id().hash(state);
    }
}

/// A redraw per burst of changes: what queued while the app drew is one redraw, not many; a
/// program's copies (OSC 52) come before it, each on its own. The stream ends with the session -
/// iced_term panicked when its channel closed.
fn changes(watch: &Watch) -> impl Stream<Item = Event> + use<> {
    let id = watch.0.id();
    stream::unfold(Some(watch.0.subscribe()), move |receiver| async move {
        let mut receiver = receiver?;
        let mut events = Vec::new();
        let mut ended = match receiver.recv().await {
            Ok(event) => burst(id, event, &mut events),
            Err(RecvError::Closed) => true,
            Err(RecvError::Lagged(_)) => false,
        };
        while !ended {
            match receiver.try_recv() {
                Ok(event) => ended = burst(id, event, &mut events),
                Err(TryRecvError::Closed) => ended = true,
                Err(TryRecvError::Lagged(_)) => {}
                Err(TryRecvError::Empty) => break,
            }
        }
        events.push(Event::Redraw(id));
        Some((events, (!ended).then_some(receiver)))
    })
    .flat_map(stream::iter)
}

/// Takes one session event of a burst into `events`; whether the session ended.
fn burst(id: TermId, event: TermEvent, events: &mut Vec<Event>) -> bool {
    match event {
        TermEvent::Exited(_) => return true,
        // Only the clipboard: Windows has no primary selection to fill.
        TermEvent::Ui(TermUiEvent::ClipboardStore(ClipboardType::Clipboard, text))
            if text.len() <= rc_term::osc::MAX_CLIPBOARD =>
        {
            events.push(Event::Copy(id, text));
        }
        _ => {}
    }
    false
}

#[cfg(test)]
#[path = "terminal_tests.rs"]
mod tests;
