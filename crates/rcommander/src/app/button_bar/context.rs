//! The context menu of a bar (RC-110-15), as Total Commander's: a right click on a button, or
//! beside the buttons, and Shift+F10 or the context-menu key while the bar has the keyboard
//! (Alt+Shift+F11, Alt+Shift+F12) open it. On a button it offers Change..., Delete and Insert
//! button... (TC's Change and Delete, rCommander's insert of RC-100-87); everywhere Edit bar...,
//! Symbol size with 16, 24, 32 and 48 pixels - the sizes of TC's own symbols - and Other..., which
//! opens Settings > Appearance > Window, Flat buttons with its check mark, and Hide bar.
//!
//! It is every drawn menu (`popup/menu.rs`): a letter takes or moves, Enter or Space take the
//! entry, Escape, Shift+F10 and the menu key close it. Symbol size opens its sizes beside it - the
//! pointer, Enter, Space or Right -, and Left goes back.
//! The menu stands under the button (beside it in the vertical bar), or under the bar's start
//! for a click beside the buttons, kept inside the bar's length ([`spot`]). Drawn by
//! `context_view.rs`. Each entry is reached by the menu's own keys, as in every menu rCommander
//! draws; the bar itself is reached by its keys.

use iced::{
    Point, Rectangle, Task,
    advanced::widget::{Id, Operation, operate, operation::Outcome},
};
use rc_engine::{
    BarKind, BarPlace, ButtonBarId, Chord, Command,
    settings::{FLAT_KEY, ICON_SIZE_KEY},
};
use serde_json::Value;

use super::{App, BarSettings, BbMsg, Effect, view, wrap};
use crate::{
    app::{
        Message,
        escape::escape,
        popup,
        settings::{SettingsMessage, Tab},
    },
    i18n::t,
};

/// The symbol sizes the menu offers: those Total Commander's own symbols come in.
pub const SIZES: [u16; 4] = [16, 24, 32, 48];
/// How far from the bar's start the menu stands for a click beside the buttons.
const INDENT: f32 = 8.0;
/// The gap between the button or the bar and the menu.
const GAP: f32 = 2.0;

/// What an entry does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// The button in the bars' window.
    Change,
    /// The button out of the bar.
    Delete,
    /// A new button after it, in the bars' window.
    Insert,
    /// The bar in the bars' window.
    EditBar,
    /// The sizes below.
    IconSize,
    /// `buttonbar.flat` turned over.
    Flat,
    /// The bar hidden.
    Hide,
    /// `buttonbar.icon_size` set.
    Size(u16),
    /// Settings > Appearance > Window, where any size from 16 to 48 is typed.
    OtherSize,
}

/// One entry as the menu shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub entry: Entry,
    pub label: String,
    /// Whether it has its check mark - flat buttons on, the size in force -, of one that can.
    pub checked: Option<bool>,
    /// The entries of the menu it opens beside it.
    pub inside: Vec<Item>,
}

/// The open menu.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarMenu {
    /// The bar it was opened on.
    pub place: BarPlace,
    pub bar: ButtonBarId,
    /// The button it was opened for; `None` beside the buttons.
    pub button: Option<usize>,
    /// Its top-left corner in the window; `None` until measured.
    pub at: Option<Point>,
}

/// What the menu's entries say.
#[derive(Debug, Clone, PartialEq)]
pub enum CtxMsg {
    /// Where the menu stands; `None` when the bar is not shown.
    Placed(Option<Point>),
    /// This entry of this menu was chosen; after [`CtxMsg::Close`].
    Pick(BarMenu, Entry),
    /// The menu closed.
    Close,
}

/// The entries for a menu opened on a button (`button`) or beside the buttons.
pub fn entries(button: bool) -> Vec<Entry> {
    let own: &[Entry] = if button {
        &[Entry::Change, Entry::Delete, Entry::Insert]
    } else {
        &[]
    };
    let bar = [Entry::EditBar, Entry::IconSize, Entry::Flat, Entry::Hide];
    own.iter().copied().chain(bar).collect()
}

/// The entries of Symbol size.
fn sizes() -> impl Iterator<Item = Entry> {
    let sizes = SIZES.iter().map(|&size| Entry::Size(size));
    sizes.chain([Entry::OtherSize])
}

/// The words of `entry` in the bar at `place`.
fn label(entry: Entry, place: BarPlace) -> String {
    match entry {
        Entry::Change => t!("button_bar.menu.change").to_owned(),
        Entry::Delete => t!("button_bar.menu.delete").to_owned(),
        Entry::Insert => t!("button_bar.menu.insert").to_owned(),
        Entry::EditBar => t!("button_bar.menu.edit_bar").to_owned(),
        Entry::IconSize => t!("button_bar.menu.icon_size").to_owned(),
        Entry::Flat => t!("button_bar.menu.flat").to_owned(),
        Entry::Hide => match place {
            BarPlace::Horizontal => t!("button_bar.menu.hide").to_owned(),
            BarPlace::Vertical => t!("button_bar.menu.hide_vertical").to_owned(),
        },
        Entry::Size(size) => t!("button_bar.menu.size", size = size),
        Entry::OtherSize => t!("button_bar.menu.other_size").to_owned(),
    }
}

impl BarMenu {
    pub fn new(place: BarPlace, bar: ButtonBarId, button: Option<usize>) -> Self {
        Self {
            place,
            bar,
            button,
            at: None,
        }
    }

    /// The entries as the menu shows them, with the marks `settings` give.
    pub fn items(&self, settings: &BarSettings) -> Vec<Item> {
        let item = |entry, inside| Item {
            entry,
            label: label(entry, self.place),
            checked: match entry {
                Entry::Flat => Some(settings.flat),
                Entry::Size(size) => Some(settings.icon_size == size),
                Entry::OtherSize => Some(!SIZES.contains(&settings.icon_size)),
                _ => None,
            },
            inside,
        };
        let entries = entries(self.button.is_some()).into_iter();
        entries
            .map(|entry| match entry {
                Entry::IconSize => {
                    item(entry, sizes().map(|size| item(size, Vec::new())).collect())
                }
                _ => item(entry, Vec::new()),
            })
            .collect()
    }
}

/// Where the menu stands for the bar at `place`, laid out at `bar`, opened for the button at
/// `button` or beside the buttons: under the button (beside it in the vertical bar), else at the
/// bar's start; kept inside the bar's length.
pub fn spot(place: BarPlace, bar: Rectangle, button: Option<Rectangle>) -> Point {
    let card = popup::card_height(entries(true).len());
    match place {
        BarPlace::Horizontal => {
            let (x, y) = match button {
                Some(button) => (button.x, button.y + button.height + GAP),
                None => (bar.x + INDENT, bar.y + bar.height + GAP),
            };
            let x = x.min(bar.x + bar.width - popup::WIDTH).max(bar.x);
            Point::new(x, y)
        }
        BarPlace::Vertical => {
            let y = button.map_or(bar.y + INDENT, |button| button.y);
            let y = y.min(bar.y + bar.height - card).max(bar.y);
            Point::new(bar.x + bar.width + GAP, y)
        }
    }
}

/// Measures the bar at `place` and the button at `button`, and answers where the menu stands.
fn measure(place: BarPlace, button: Option<usize>) -> Task<Message> {
    let bounds = Bounds {
        bar: view::bar_id(place),
        button: button.map(|at| view::item_id(place, at)),
        found_bar: None,
        found_button: None,
    };
    operate(bounds).map(move |(bar, item)| {
        let at = bar.map(|bar| spot(place, bar, item));
        wrap(BbMsg::Ctx(CtxMsg::Placed(at)))
    })
}

/// A widget operation that finds the bar and the button.
struct Bounds {
    bar: Id,
    button: Option<Id>,
    found_bar: Option<Rectangle>,
    found_button: Option<Rectangle>,
}

impl Operation<(Option<Rectangle>, Option<Rectangle>)> for Bounds {
    fn traverse(
        &mut self,
        operate: &mut dyn FnMut(&mut dyn Operation<(Option<Rectangle>, Option<Rectangle>)>),
    ) {
        operate(self);
    }

    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        let Some(id) = id else {
            return;
        };
        if *id == self.bar {
            self.found_bar = Some(bounds);
        } else if self.button.as_ref() == Some(id) {
            self.found_button = Some(bounds);
        }
    }

    fn finish(&self) -> Outcome<(Option<Rectangle>, Option<Rectangle>)> {
        Outcome::Some((self.found_bar, self.found_button))
    }
}

impl App {
    /// The context menu of the bar at `place`, for the button at `button` or beside the buttons;
    /// a separator counts as beside them. Any other menu of the bars closes.
    pub(super) fn open_bar_context(
        &mut self,
        place: BarPlace,
        button: Option<usize>,
    ) -> Vec<Effect> {
        let Some(bar) = self.button_bar.shown(place) else {
            return Vec::new();
        };
        let button = button.filter(|&at| {
            bar.spec
                .items
                .get(at)
                .is_some_and(|item| item.button().is_some())
        });
        let menu = BarMenu::new(place, bar.id, button);
        self.button_bar.menu = None;
        self.button_bar.context = Some(menu);
        vec![Effect::Task(measure(place, button))]
    }

    /// A message of the open context menu.
    pub(super) fn on_bar_context(&mut self, message: CtxMsg) -> Vec<Effect> {
        let ui = &mut self.button_bar;
        match message {
            CtxMsg::Pick(menu, entry) => return self.run_context_entry(menu, entry),
            CtxMsg::Close => self.menu_shut |= ui.context.take().is_some(),
            CtxMsg::Placed(Some(at)) => {
                if let Some(menu) = &mut ui.context {
                    menu.at = Some(at);
                }
            }
            // The bar is not shown.
            CtxMsg::Placed(None) => ui.context = None,
        }
        Vec::new()
    }

    /// A key that the open menu did not take itself: before it is drawn, or F10 as Escape.
    pub(super) fn bar_context_key(&mut self, chord: &Chord) -> Vec<Effect> {
        if *chord == escape() {
            self.button_bar.context = None;
        }
        Vec::new()
    }

    /// Does what `entry` of `menu` says.
    fn run_context_entry(&mut self, menu: BarMenu, entry: Entry) -> Vec<Effect> {
        let BarMenu {
            place, bar, button, ..
        } = menu;
        let set = |key: &str, value: Value| Command::SetSetting {
            key: key.to_owned(),
            value,
        };
        match (entry, button) {
            (Entry::Change, Some(button)) => self.open_button_bar_window(Some((bar, Some(button)))),
            (Entry::Delete, Some(button)) => self.delete_button(bar, button),
            (Entry::Insert, Some(button)) => self.insert_in_bar_window(bar, button),
            (Entry::EditBar, _) => self.open_button_bar_window(Some((bar, None))),
            (Entry::Flat, _) => {
                let flat = !self.button_bar.settings.flat;
                vec![Effect::Dispatch(
                    self.active,
                    vec![set(FLAT_KEY, Value::Bool(flat))],
                )]
            }
            (Entry::Size(size), _) => vec![Effect::Dispatch(
                self.active,
                vec![set(ICON_SIZE_KEY, Value::from(size))],
            )],
            (Entry::OtherSize, _) => {
                self.apply(Message::Settings(SettingsMessage::OpenTab(Tab::Bars)))
            }
            (Entry::Hide, _) => {
                let kind = match place {
                    BarPlace::Horizontal => BarKind::ButtonBar,
                    BarPlace::Vertical => BarKind::VerticalButtonBar,
                };
                if self
                    .button_bar
                    .focus
                    .is_some_and(|focus| focus.place == place)
                {
                    self.button_bar.focus = None;
                }
                // Off, whatever the window last read: the bar is shown, so its setting is on.
                vec![Effect::Dispatch(
                    self.active,
                    vec![set(kind.setting_key(), Value::Bool(false))],
                )]
            }
            // Symbol size only opens its sizes, and a button's entry needs a button.
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
#[path = "context_tests.rs"]
mod tests;
