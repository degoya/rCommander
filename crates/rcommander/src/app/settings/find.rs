//! The search over the settings' pages (RC-120-71): the field above the page list finds a setting by
//! the words of its label, its help, its choices or its key, and a page or a tab by its title. While
//! something is typed the hits take the page's place; a hit chosen - Enter takes the first - turns
//! to its page and tab, scrolls its row into view, gives its control the keyboard and frames the
//! row until the page is turned. Ctrl+F goes to the field, Escape leaves the search.

use iced::{
    Border, Element, Length, Rectangle, Task, Vector,
    advanced::widget::{
        Id, Operation, operate,
        operation::{Focusable, Outcome, Scrollable, scrollable::AbsoluteOffset},
    },
    widget::{Column, button, column, container, operation, scrollable, text_input},
};
use rc_engine::{
    Chord,
    settings::{SettingKind, SettingSpec},
};

use super::{
    Page, SettingsMessage,
    tabs::{self, Tab},
    view::{hint, label, page_title},
    wrap,
};
use crate::{
    app::{App, Effect, Message, escape::escape},
    i18n::{lookup, t},
    theme::{self, Tokens, focus, mnemonic},
};

/// The search field's id.
pub const FIELD: &str = "settings.find";
/// The id of the framed row's container.
const ROW: &str = "settings.found";
/// The room kept above the row scrolled to.
const ABOVE: f32 = 24.0;

/// Where a hit leads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Page(Page),
    Tab(Tab),
    /// The row of a setting, by its key.
    Row(&'static str),
}

#[derive(Debug, Clone)]
pub enum FindMsg {
    Text(String),
    Go(Target),
    /// Enter in the field: the first hit.
    First,
}

/// What is typed, and the row a hit led to.
#[derive(Debug, Default)]
pub struct Find {
    text: String,
    found: Option<&'static str>,
}

impl Find {
    /// Whether the hits are shown in the page's place.
    pub fn searching(&self) -> bool {
        !self.text.trim().is_empty()
    }

    /// The key of the row to frame.
    pub fn found(&self) -> Option<&'static str> {
        self.found
    }

    /// Nothing searched, nothing framed: the page was turned.
    pub fn clear(&mut self) {
        self.text.clear();
        self.found = None;
    }
}

/// A hit: where it leads, its name, and the page and tab it is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub target: Target,
    pub name: String,
    pub place: String,
}

/// A label without the mark of its access key.
fn plain(text: &str) -> String {
    mnemonic::Label::parse(text).text.to_string()
}

/// "Appearance > Bars", or the page alone.
pub fn place_of(page: Page, tab: Option<Tab>) -> String {
    match tab {
        Some(tab) => format!("{} > {}", page_title(page), tabs::title(tab)),
        None => page_title(page).to_owned(),
    }
}

/// What a setting is found by besides its name.
fn words_of(spec: &SettingSpec) -> String {
    let mut words = format!("{} {}", lookup(spec.help), spec.key);
    if let SettingKind::Choice { choices, .. } = spec.kind {
        for choice in choices {
            words.push(' ');
            words.push_str(&plain(lookup(choice.label)));
        }
    }
    words
}

/// The hits of `text`, those whose name holds every word first; within a rank in the pages' order.
pub fn hits(text: &str) -> Vec<Hit> {
    let typed = text.to_lowercase();
    let typed: Vec<&str> = typed.split_whitespace().collect();
    if typed.is_empty() {
        return Vec::new();
    }
    let holds = |text: &str| {
        let text = text.to_lowercase();
        typed.iter().all(|word| text.contains(word))
    };
    let (mut named, mut other) = (Vec::new(), Vec::new());
    let mut take = |target, name: String, place: String, words: &str| {
        if holds(&name) {
            named.push(Hit {
                target,
                name,
                place,
            });
        } else if holds(&format!("{name} {place} {words}")) {
            other.push(Hit {
                target,
                name,
                place,
            });
        }
    };
    for page in Page::ALL {
        let title = page_title(page).to_owned();
        if holds(&title) {
            take(Target::Page(page), title.clone(), String::new(), "");
        }
        let tabs = tabs::of(page);
        for tab in &tabs {
            let name = tabs::title(*tab).to_owned();
            if holds(&name) {
                take(Target::Tab(*tab), name, title.clone(), "");
            }
        }
        let shown: Vec<Option<Tab>> = if tabs.is_empty() {
            vec![None]
        } else {
            tabs.into_iter().map(Some).collect()
        };
        for tab in shown {
            let place = place_of(page, tab);
            for spec in tabs::rows(page, tab) {
                if tabs::here(spec.key) && tabs::shown_now(spec.key, false) {
                    let name = plain(lookup(spec.label));
                    take(Target::Row(spec.key), name, place.clone(), &words_of(spec));
                }
            }
        }
    }
    named.append(&mut other);
    named
}

fn message(message: FindMsg) -> Message {
    wrap(SettingsMessage::Find(message))
}

/// The search field above the page list.
pub fn field(find: &Find) -> Element<'_, Message> {
    // field-label: the field is the list's own search; its placeholder names it
    text_input(t!("settings.find"), &find.text)
        .id(Id::new(FIELD))
        .on_input(|text| message(FindMsg::Text(text)))
        .on_submit(message(FindMsg::First))
        .style(theme::text_field)
        .size(theme::TEXT_SIZE)
        .font(theme::UI_FONT)
        .padding([5, 8])
        .width(Length::Fill)
        .into()
}

/// The hits in the page's place.
pub fn hits_view<'a>(find: &Find, tokens: &'static Tokens) -> Element<'a, Message> {
    let hits = hits(&find.text);
    if hits.is_empty() {
        return container(hint(t!("settings.find.none"), tokens))
            .padding([0, 12])
            .into();
    }
    let rows = hits.into_iter().map(|hit| {
        let go = message(FindMsg::Go(hit.target));
        let mut face = column![label(hit.name.clone())].spacing(2);
        if !hit.place.is_empty() {
            face = face.push(hint(hit.place, tokens));
        }
        let face = button(face)
            .width(Length::Fill)
            .padding([6, 10])
            .style(move |_, status| theme::page_entry(tokens, false, status))
            .on_press(go.clone());
        focus::button(face, &hit.name, Some(go))
    });
    scrollable(Column::with_children(rows).spacing(2).padding([0, 12]))
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// The row a hit led to, framed.
pub fn framed<'a>(row: Element<'a, Message>, tokens: &'static Tokens) -> Element<'a, Message> {
    container(row)
        .id(Id::new(ROW))
        .padding(8)
        .width(Length::Fill)
        .style(move |_| container::Style {
            border: Border::default()
                .rounded(4.0)
                .width(2.0)
                .color(tokens.accent),
            ..container::Style::default()
        })
        .into()
}

impl App {
    /// The search's keys: Ctrl+F to the field, Escape out of a search.
    pub(super) fn settings_find_key(&mut self, chord: &Chord) -> Option<Vec<Effect>> {
        let dialog = self.settings.as_mut()?;
        if chord.key == "F" && chord.ctrl && !chord.alt && !chord.shift {
            return Some(vec![Effect::Task(operation::focus(Id::new(FIELD)))]);
        }
        if *chord == escape() && dialog.find.searching() {
            dialog.find.clear();
            return Some(Vec::new());
        }
        None
    }

    /// A message of the search.
    pub(super) fn find_message(&mut self, message: FindMsg) -> Vec<Effect> {
        let Some(dialog) = self.settings.as_mut() else {
            return Vec::new();
        };
        let target = match message {
            FindMsg::Text(text) => {
                dialog.find.text = text;
                dialog.find.found = None;
                return Vec::new();
            }
            FindMsg::Go(target) => target,
            FindMsg::First => match hits(&dialog.find.text).first() {
                Some(hit) => hit.target,
                None => return Vec::new(),
            },
        };
        let (page, tab, key) = match target {
            Target::Page(page) => (page, None, None),
            Target::Tab(tab) => (tabs::page_of(tab), Some(tab), None),
            Target::Row(key) => match tabs::place(key) {
                Some((page, tab)) => (page, tab, Some(key)),
                None => return Vec::new(),
            },
        };
        if let Some(tab) = tab {
            self.settings_tabs.choose(tab);
        }
        let mut effects = self.turn_to(page);
        if let Some(dialog) = self.settings.as_mut() {
            dialog.find.found = key;
        }
        if key.is_some() {
            effects.push(Effect::Task(operate(Locate::of(ROW, true)).discard()));
        }
        effects
    }
}

/// Scrolls the container `id` of a page - a question just asked - into view when a part of it is
/// out of sight; the keyboard stays where it is.
pub(super) fn reveal(id: &'static str) -> Task<Message> {
    operate(Locate::of(id, false)).discard()
}

/// The first pass: where the row - the framed one, or a question - is in the area it scrolls in.
struct Locate {
    row: Id,
    /// The row is scrolled to even in sight, and its first control gets the keyboard.
    focus: bool,
    /// How many scrolling areas came before the one looked at, and where that one is.
    areas: usize,
    area: Rectangle,
    /// How far that one is scrolled down.
    scrolled: f32,
    /// The area that holds the row, and the row's place in it.
    found: Option<(usize, f32)>,
    /// The whole row is in sight.
    shown: bool,
}

impl Locate {
    fn of(row: &'static str, focus: bool) -> Self {
        Self {
            row: Id::new(row),
            focus,
            areas: 0,
            area: Rectangle::default(),
            scrolled: 0.0,
            found: None,
            shown: false,
        }
    }
}

impl Operation for Locate {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        if id == Some(&self.row) && self.areas > 0 {
            let top = bounds.y - self.area.y;
            self.found = Some((self.areas, top));
            self.shown =
                top >= self.scrolled && top + bounds.height <= self.scrolled + self.area.height;
        }
    }

    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        bounds: Rectangle,
        _content: Rectangle,
        translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        self.areas += 1;
        self.area = bounds;
        self.scrolled = translation.y;
    }

    fn finish(&self) -> Outcome<()> {
        match self.found {
            Some(_) if self.shown && !self.focus => Outcome::None,
            Some((area, top)) => Outcome::Chain(Box::new(Reveal {
                row: self.row.clone(),
                focus: self.focus,
                area,
                top: (top - ABOVE).max(0.0),
                areas: 0,
                next: false,
                inside: false,
                given: false,
            })),
            None => Outcome::None,
        }
    }
}

/// The second pass: the area scrolled to the row and, with `focus`, the keyboard given to the
/// row's first control.
struct Reveal {
    row: Id,
    focus: bool,
    area: usize,
    top: f32,
    areas: usize,
    /// The row's container was just seen: what is traversed next is in it.
    next: bool,
    inside: bool,
    given: bool,
}

impl Operation for Reveal {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        let outer = self.inside;
        self.inside |= std::mem::take(&mut self.next);
        operate(self);
        self.inside = outer;
    }

    fn container(&mut self, id: Option<&Id>, _bounds: Rectangle) {
        self.next = id == Some(&self.row);
    }

    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        _bounds: Rectangle,
        _content: Rectangle,
        _translation: Vector,
        state: &mut dyn Scrollable,
    ) {
        self.areas += 1;
        if self.areas == self.area {
            state.scroll_to(AbsoluteOffset {
                x: None,
                y: Some(self.top),
            });
        }
    }

    fn focusable(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Focusable) {
        if !self.focus {
            return;
        }
        if self.inside && !self.given {
            state.focus();
            self.given = true;
        } else if state.is_focused() {
            state.unfocus();
        }
    }
}

#[cfg(test)]
#[path = "find_tests.rs"]
mod tests;
