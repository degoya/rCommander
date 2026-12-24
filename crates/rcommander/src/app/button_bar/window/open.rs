//! Opening the button bars' window: on the bar shown, on the bar or the button of a menu, and with
//! a new button in it. An open window with changes keeps them (RC-130-38): the same bar goes to
//! the button asked for in the bar as edited, another bar waits until the changes are saved.

use iced::widget::{Id, operation};
use rc_engine::{BarItem, BarPlace, ButtonBar, ButtonBarId};

use super::{BarWindow, NAME_FIELD, blank_button};
use crate::{
    app::{App, Effect, dialog_windows::DialogWindow, unsaved::Editing as _},
    i18n::t,
};

impl BarWindow {
    /// The window, open with changes, asked for `at`: the cursor goes to that item of `stored`, the
    /// bar as the engine has it, wherever the changes moved it. Whether it shows what was asked.
    fn go_to(
        &mut self,
        stored: Option<&ButtonBar>,
        at: Option<(ButtonBarId, Option<usize>)>,
    ) -> bool {
        let Some((bar, item)) = at else {
            return true;
        };
        if self.bar != Some(bar) {
            self.note = Some((t!("button_bar.unsaved").to_owned(), true));
            return false;
        }
        self.asking = false;
        self.import = None;
        self.picker = None;
        self.unsaved = None;
        if let Some(item) = item {
            let wanted = stored.and_then(|bar| bar.spec.items.get(item));
            let found = self.items.iter().position(|kept| Some(kept) == wanted);
            // One changed or removed meanwhile: its place in the bar.
            let last = self.items.len().checked_sub(1);
            self.cursor = found.or(last.map(|last| item.min(last)));
        }
        true
    }
}

impl App {
    /// Opens the window on `at` - a bar and the item to put the cursor on - or on the bar the
    /// button bar shows; brings it to the front when open, its unsaved changes kept.
    pub(in crate::app) fn open_button_bar_window(
        &mut self,
        at: Option<(ButtonBarId, Option<usize>)>,
    ) -> Vec<Effect> {
        self.show_bar_window(at).0
    }

    /// "Insert button": the window on bar `bar` with a new button after `after`.
    pub(in crate::app) fn insert_in_bar_window(
        &mut self,
        bar: ButtonBarId,
        after: usize,
    ) -> Vec<Effect> {
        let (effects, shown) = self.show_bar_window(Some((bar, Some(after))));
        if let Some(window) = self.button_bar.window.as_mut().filter(|_| shown) {
            window.insert(BarItem::Button(blank_button()));
        }
        effects
    }

    /// The window on `at`, and whether it shows that: one with changes to another bar does not.
    fn show_bar_window(&mut self, at: Option<(ButtonBarId, Option<usize>)>) -> (Vec<Effect>, bool) {
        let bar = match at {
            Some((id, _)) => self.button_bar.bar(id),
            None => self.button_bar.shown(BarPlace::Horizontal),
        }
        .or_else(|| self.button_bar.bars.first())
        .cloned();
        let front = self.button_bar.window.is_some();
        let mut shown = true;
        if let Some(window) = self
            .button_bar
            .window
            .as_mut()
            .filter(|window| window.changed())
        {
            shown = window.go_to(bar.as_ref(), at);
        } else {
            let mut window = bar.as_ref().map(BarWindow::of).unwrap_or_default();
            if let Some((_, Some(item))) = at
                && item < window.items.len()
            {
                window.cursor = Some(item);
            }
            self.button_bar.window = Some(window);
        }
        let mut effects = if front {
            self.dialog_window_front(DialogWindow::ButtonBar)
        } else {
            Vec::new()
        };
        effects.push(Effect::Task(operation::focus(Id::new(NAME_FIELD))));
        (effects, shown)
    }
}
