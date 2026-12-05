//! Renaming by clicking twice slowly on a name (RC-120-03), as Total Commander does
//! (`InplaceRename=1` in `wincmd.ini`, on by default) and the Explorer: a plain press on the name
//! of the entry that already has the cursor, in the active panel, opens Shift+F6's editor in the
//! list once [`DELAY`] passed without another press. A double-click opens as before; a key,
//! another press, a drag or the cursor on another entry before then ends it, and so does a press
//! right after a double-click (the third of a triple click). In the full view only the name
//! counts, not the other columns; in the brief view and the thumbnails the whole cell is the name.
//! Setting `mouse.click_twice_renames`, on.

use std::time::{Duration, Instant};

use iced::{Element, Task, widget::mouse_area};
use rc_engine::{
    EngineEvent, PanelId, VfsPath,
    settings::{CLICK_RENAMES_KEY, stored_bool},
};

use super::{DragMsg, wrap};
use crate::app::{App, Effect, Message};

/// How long after the press the editor opens: past the double-click time (iced counts 300 ms),
/// about the system's own (`GetDoubleClickTime`, 500 ms by default).
pub const DELAY: Duration = Duration::from_millis(500);

/// What the slow click remembers between the press and its timer.
#[derive(Debug, Default)]
pub struct SlowRename {
    /// `mouse.click_twice_renames`.
    on: bool,
    /// The press being handled landed on a name ([`DragMsg::NamePress`]).
    on_name: bool,
    /// Counts the presses, so the timer of an earlier one finds itself stale.
    turn: u64,
    /// The press that renames when its timer comes.
    pending: Option<Pending>,
    /// When the last double-click opened an entry.
    opened: Option<Instant>,
}

/// The entry a pending slow click renames, by name, so a reread or another order keeps it.
#[derive(Debug)]
struct Pending {
    turn: u64,
    panel: PanelId,
    folder: VfsPath,
    name: String,
}

impl SlowRename {
    /// A key, a double-click or a drag: the pending slow click renames nothing.
    pub fn cancel(&mut self) {
        self.pending = None;
    }
}

/// Whether `event` is the change of `mouse.click_twice_renames`.
pub fn concerns(event: &EngineEvent) -> bool {
    matches!(event, EngineEvent::SettingChanged { key } if key == CLICK_RENAMES_KEY)
}

/// `name`, the name of `row` in panel `side`, pressed: a click on the row that may rename, and a
/// double-click that opens it as the row's own does (the press stays with the name).
pub fn name_area<'a>(
    name: impl Into<Element<'a, Message>>,
    side: PanelId,
    row: usize,
) -> Element<'a, Message> {
    mouse_area(name)
        .on_press(wrap(DragMsg::NamePress(side, row)))
        .on_double_click(Message::Open(side, row))
        .into()
}

impl App {
    /// Sees every message before the window does: a press on a name becomes the row's click and
    /// is remembered as one on the name; a double-click or a key ends a pending slow click.
    pub(in crate::app) fn name_press(&mut self, message: Message) -> Message {
        let slow = &mut self.drag.slow;
        match message {
            Message::Drag(DragMsg::NamePress(panel, row)) => {
                slow.on_name = true;
                Message::Click(panel, row)
            }
            Message::Click(..) => {
                slow.on_name = false;
                message
            }
            Message::Open(..) => {
                slow.cancel();
                slow.opened = Some(Instant::now());
                message
            }
            Message::Key(_) | Message::KeyCaptured(_) => {
                slow.cancel();
                message
            }
            _ => message,
        }
    }

    /// A click on `row` of `panel`, before the cursor moves: the timer of a slow click when the
    /// press was a plain one on the name of the entry under the cursor of the active panel.
    pub(super) fn slow_press(&mut self, panel: PanelId, row: usize) -> Option<Effect> {
        let held = self.modifiers_held();
        let pane = &self.panes[panel.index()];
        let slow = &mut self.drag.slow;
        slow.turn += 1;
        slow.pending = None;
        let on_name = std::mem::take(&mut slow.on_name);
        let after_open = slow.opened.is_some_and(|at| at.elapsed() < DELAY);
        let plain = !(held.ctrl || held.shift || held.alt);
        if !slow.on || !on_name || after_open || !plain || panel != self.active {
            return None;
        }
        if row != pane.cursor_row() {
            return None;
        }
        let name = pane
            .entry_index(row)
            .and_then(|index| pane.entries().get(index))?
            .name
            .clone();
        let turn = slow.turn;
        slow.pending = Some(Pending {
            turn,
            panel,
            folder: pane.state.path.clone(),
            name,
        });
        let due = Task::perform(tokio::time::sleep(DELAY), move |()| {
            wrap(DragMsg::RenameDue(turn))
        });
        Some(Effect::Task(due))
    }

    /// The timer of press `turn`: the editor opens when nothing ended the slow click - the
    /// button is up, no drag, the same entry under the cursor of the still active panel.
    pub(super) fn rename_due(&mut self, turn: u64) -> Vec<Effect> {
        let Some(pending) = self
            .drag
            .slow
            .pending
            .take_if(|pending| pending.turn == turn)
        else {
            return Vec::new();
        };
        if self.drag.gesture.tracking() || self.main_locked() || pending.panel != self.active {
            return Vec::new();
        }
        let state = &self.pane(pending.panel).state;
        let same = state.path == pending.folder
            && state
                .cursor_entry()
                .is_some_and(|entry| entry.name == pending.name);
        if !same {
            return Vec::new();
        }
        self.open_inline_rename(pending.panel)
    }

    /// The stored `mouse.click_twice_renames`, read.
    pub(super) fn set_click_renames(&mut self, on: bool) {
        self.drag.slow.on = on;
    }

    /// Reads `mouse.click_twice_renames` (the start, and after it changed).
    pub(in crate::app) fn click_renames_task(&self) -> Task<Message> {
        let Some(db) = self.db.clone() else {
            return Task::none();
        };
        Task::perform(
            async move { stored_bool(&db, CLICK_RENAMES_KEY).await },
            |on| wrap(DragMsg::ClickRenames(on)),
        )
    }
}

#[cfg(test)]
#[path = "slow_rename_tests.rs"]
mod tests;
