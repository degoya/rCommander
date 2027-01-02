//! The open command palette: what was typed and what it finds, the chosen row, and its keys.

use rc_engine::Chord;
use rcubes::palette::{self as found, Event, Finder, Outcome};

use super::{Action, Entry, PAGE};
use crate::i18n::t;

/// The open palette. What the query finds, and in which order, is decided here; the `finder` keeps
/// the query, the chosen row and the page in sight for rCubes' palette, which draws it.
#[derive(Debug, Clone)]
pub struct Palette {
    entries: Vec<Entry>,
    /// The entries the query matches, by index, in the order shown.
    pub shown: Vec<usize>,
    /// Holds no entry of its own, only the rows [`Self::filter`] puts behind them, each with the
    /// index of its entry.
    pub(super) finder: Finder<usize>,
    /// How many rows have room.
    rows: usize,
}

impl Palette {
    pub fn new(entries: Vec<Entry>) -> Self {
        let mut palette = Self {
            entries,
            shown: Vec::new(),
            finder: Finder::new(Vec::new()).page(PAGE),
            rows: PAGE,
        };
        palette.filter();
        palette
    }

    pub fn entry(&self, index: usize) -> Option<&Entry> {
        self.entries.get(index)
    }

    /// The entries whose label or keys hold every word of the query, ignoring case.
    fn filter(&mut self) {
        let query = self.finder.typed().to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        self.shown = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                let text =
                    format!("{} {} {}", entry.label, entry.keys, entry.chords).to_lowercase();
                words.iter().all(|word| text.contains(word))
            })
            .map(|(index, _)| index)
            .collect();
        let rows = self.shown.iter().filter_map(|index| {
            let entry = self.entries.get(*index)?;
            let row = found::Entry::new(entry.label.as_str(), Some(*index)).keys(&entry.keys);
            // The themes the modes draw with (RC-100-55).
            Some(if entry.current {
                row.note(t!("palette.theme.current"))
            } else {
                row
            })
        });
        self.finder.behind(rows.collect());
    }

    /// Does what was done in the palette: typed, chosen, taken.
    pub(super) fn on_event(&mut self, event: Event) -> PaletteKey {
        let typed = matches!(event, Event::Typed(_));
        if let Event::Room(rows) = event {
            self.rows = rows.clamp(1, PAGE);
        }
        let outcome = self.finder.update(event);
        if typed {
            self.filter();
        }
        self.turn_page();
        match outcome {
            Outcome::Stay => PaletteKey::Stay,
            Outcome::Close => PaletteKey::Close,
            Outcome::Run(index) => self.entry(index).map_or(PaletteKey::Stay, |entry| {
                PaletteKey::Run(entry.action.clone())
            }),
        }
    }

    /// The page ends with the chosen row, also on the way up; the first page starts the list.
    fn turn_page(&mut self) {
        let first = (self.selected() + 1).saturating_sub(self.rows);
        for by in [isize::MIN, first as isize] {
            self.finder.update(Event::Turn(by));
        }
    }

    pub fn set_query(&mut self, query: String) {
        self.on_event(Event::Typed(query));
    }

    /// The chosen row of `shown`.
    pub fn selected(&self) -> usize {
        let chosen = self.finder.chosen().and_then(found::Entry::action);
        self.shown
            .iter()
            .position(|index| Some(index) == chosen)
            .unwrap_or_default()
    }

    /// The action of shown row `index`.
    #[cfg(test)]
    pub(in crate::app) fn action(&self, index: usize) -> Option<Action> {
        let entry = self.shown.get(index)?;
        self.entries.get(*entry).map(|entry| entry.action.clone())
    }
}

/// What a key does to the palette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaletteKey {
    Stay,
    Close,
    Run(Action),
}

/// The palette's own keys; every other key stays with its field.
pub fn key(palette: &mut Palette, chord: &Chord) -> PaletteKey {
    let plain = chord.is_plain();
    match chord.key.as_str() {
        "Escape" => PaletteKey::Close,
        "Enter" if plain => palette.on_event(Event::Take),
        "ArrowDown" if plain => palette.on_event(Event::Step(1)),
        "ArrowUp" if plain => palette.on_event(Event::Step(-1)),
        "PageDown" if plain => palette.on_event(Event::Page(1)),
        "PageUp" if plain => palette.on_event(Event::Page(-1)),
        _ => PaletteKey::Stay,
    }
}
