//! Drag and drop (RC-080-01), after Total Commander: entries dragged from one panel onto the
//! other open the copy dialog of F5 (with Shift the move dialog of F6) for them; dragged out of
//! the window they go to the Explorer, a mail or a browser (Windows, `platform::drag_out`);
//! files the Explorer drops onto a panel are copied into its folder (with Shift moved) by the
//! operations queue, with its progress window and conflict questions. Ctrl+C, Ctrl+X and Ctrl+V
//! put files on the clipboard and take them from it the same way (`drag/clipboard.rs`).
//!
//! The gesture (`drag/gesture.rs`) starts with a press on a row; while it lasts the window
//! follows the pointer's moves, the button's release, the pointer leaving the window and the
//! window losing the focus (Alt+Tab) ([`pointer_events`]). Local entries go to the system's drag
//! as soon as the gesture starts, as in Total Commander (`drag/own.rs`): its drag image and
//! cursors, Alt+Tab, and a drop back on the other panel still opens F5's dialog. Remote entries
//! are fetched into a temporary folder before they leave the window (`drag/fetch.rs`,
//! `drag/temp.rs`); above a size the person is asked first (`drag/view.rs`). Dropped and pasted paths are hostile input (`drag/dropped.rs`); a drop lands
//! in the panel on its side of the divider, or in the maximized one.
//! A drag or a drop is a gesture of the window, not a command: MCP copies with `ops_copy`.
//! While the drag stays in the window, a sign at the pointer says what letting go does
//! (`drag/sign.rs`). A click with Ctrl or Shift marks rows (`drag/marks.rs`); a slow
//! second click on a name renames it (`drag/slow_rename.rs`, RC-120-03).

mod clipboard;
mod copy_in;
mod dropped;
mod fetch;
mod gesture;
mod marks;
mod own;
pub mod places;
mod receive;
mod sign;
mod slow_rename;
mod temp;
mod view;

use std::{
    collections::HashMap,
    path::PathBuf,
    time::{Duration, Instant},
};

use iced::{
    Point, Task,
    event::{self, Event},
    mouse, window,
};
use rc_engine::{Command, FileDialog, PanelId};

pub use self::receive::drops;
pub(super) use self::slow_rename::name_area;
use self::{
    fetch::{Fetch, FetchKey, Purpose},
    gesture::Gesture,
    temp::TempArea,
};
use super::{App, Effect, Message};
use crate::{
    i18n::t,
    platform::{
        clipboard_files::ClipboardFiles,
        drag_out::{self, DragOutcome, Pointer},
    },
};

/// How long the window waits after a dropped file for the rest of the drop: the system hands a
/// drop over one file at a time.
const SETTLE: Duration = Duration::from_millis(50);

/// The drag and drop part of the window.
#[derive(Debug, Default)]
pub struct DragUi {
    gesture: Gesture,
    /// Where the pointer was last, in the window.
    at: Point,
    /// The entries the drag in progress takes.
    names: Vec<String>,
    /// Files dropped onto the window, gathered until the drop settles.
    dropped: Vec<PathBuf>,
    /// How many more came than are taken from one drop ([`dropped::MAX_PATHS`]).
    dropped_over: usize,
    /// The fetch waiting for the person's answer (above the size limit).
    question: Option<Fetch>,
    /// The fetch waiting for the session folder, or running as a job.
    running: Option<Fetch>,
    /// Running fetches a later one took the place of: their copies are only kept (RC-130-81).
    replaced: Vec<Fetch>,
    /// Fetched copies by the listing they were fetched from, for the next drag of the same.
    fetched: HashMap<FetchKey, PathBuf>,
    temp: TempArea,
    /// The marks a click with Ctrl or Shift sets, and the anchor of a range.
    marks: marks::ClickMarks,
    /// The system's drag of local entries, until its drop settles (`drag/own.rs`).
    own: Option<own::OwnDrag>,
    /// Ctrl+V reads the clipboard.
    pasting: bool,
    /// A press on the name under the cursor, until it renames (`drag/slow_rename.rs`).
    slow: slow_rename::SlowRename,
    /// Virtual files on their way in (`drag/receive.rs`).
    receiving: receive::Receiving,
}

impl DragUi {
    /// Whether the pointer's moves are followed: from a press on a row until its release.
    pub fn tracking(&self) -> bool {
        self.gesture.tracking()
    }

    /// Whether a drag, a drop or a paste is under way that names its files by a panel's folder.
    pub fn under_way(&self) -> bool {
        let own = self.own.as_ref();
        self.tracking()
            || self.pasting
            || !self.dropped.is_empty()
            || own.is_some_and(|own| !own.over(Instant::now()))
    }

    /// Whether the size question of a fetch waits for the person.
    pub fn asking(&self) -> bool {
        self.question.is_some()
    }
}

#[derive(Debug, Clone)]
pub enum DragMsg {
    /// The pointer moved, in window coordinates, while a press may become a drag.
    Moved(Point),
    /// The left button came up.
    Released,
    /// The pointer left the window, or the window lost the focus (Alt+Tab) with a drag going on.
    Left,
    /// A drag out of the window ended; `fetched` is the temporary folder it came from.
    Ended {
        panel: PanelId,
        outcome: DragOutcome,
        fetched: Option<PathBuf>,
    },
    /// Another program dropped a file onto the window; more of the same drop may follow.
    FileDropped(PathBuf),
    /// A drop with all its files at once, from the main window's own drop target.
    FilesDropped(Vec<PathBuf>),
    /// Virtual files (`drag/receive.rs`).
    Receive(receive::ReceiveMsg),
    /// The drop is complete; where the pointer stands, where the system says.
    Settled(Option<Pointer>),
    /// The drop beside every button bar (RC-100-87): on to the panels.
    Landed {
        paths: Vec<PathBuf>,
        pointer: Option<Pointer>,
    },
    /// The answer to the size question: fetch, or not.
    Fetch(bool),
    /// The session's temporary folder was made, or could not be.
    Session(Result<PathBuf, String>),
    /// Files went to the clipboard, or did not.
    Copied { count: usize, cut: bool, ok: bool },
    /// What Ctrl+V found on the clipboard.
    Pasted(Option<ClipboardFiles>),
    /// The stored `mouse.click_clears_marks` (`drag/marks.rs`).
    ClickClears(bool),
    /// A press on the name of a row: its click, and maybe a slow one that renames.
    NamePress(PanelId, usize),
    /// The timer of the slow click of this press.
    RenameDue(u64),
    /// The stored `mouse.click_twice_renames`.
    ClickRenames(bool),
}

fn wrap(message: DragMsg) -> Message {
    Message::Drag(message)
}

/// The pointer's events while a gesture lasts (`subscription.rs` listens only then).
pub fn pointer_events(event: Event, _status: event::Status, _id: window::Id) -> Option<Message> {
    let message = match event {
        Event::Mouse(mouse::Event::CursorMoved { position }) => DragMsg::Moved(position),
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => DragMsg::Released,
        Event::Mouse(mouse::Event::CursorLeft) | Event::Window(window::Event::Unfocused) => {
            DragMsg::Left
        }
        _ => return None,
    };
    Some(wrap(message))
}

/// A file dropped onto the window, as the window's events hand it over.
pub fn file_dropped(path: PathBuf) -> Message {
    wrap(DragMsg::FileDropped(path))
}

impl App {
    /// Sees every message first: a press on a row arms the gesture, another press ends one that
    /// missed its release, the app's end removes the fetched copies. While the size question is
    /// open it has the keys and the clicks.
    pub(super) fn drag_intercept(&mut self, message: &Message) -> Option<Vec<Effect>> {
        match message {
            Message::Click(panel, row) if self.drag.question.is_none() => {
                self.drag.gesture = Gesture::press(*panel, *row);
                self.drag.own = None;
            }
            Message::Engine(event) if marks::concerns(event) => {
                return Some(vec![Effect::Task(self.click_clears_task())]);
            }
            Message::Engine(event) if slow_rename::concerns(event) => {
                return Some(vec![Effect::Task(self.click_renames_task())]);
            }
            Message::Press => {
                self.drag.gesture.pressed();
                if self.drag.question.is_some() {
                    return Some(Vec::new());
                }
            }
            // The fetched copies go first, off the window's thread; the app ends on the
            // `Saved` that follows, which finds no session folder any more.
            Message::Saved => {
                self.drag.receiving.stop();
                if let Some(folder) = self.drag.temp.take_session() {
                    // Within what the quit's limit leaves (RC-110-27): a folder not removed by
                    // then is swept by a later session.
                    let removed = super::startup::within(
                        self.quit_time_left(),
                        temp::remove_off_thread(folder),
                    );
                    let removed = Task::perform(removed, |_| Message::Saved);
                    return Some(vec![Effect::Task(removed)]);
                }
            }
            // Escape ends a drag inside the window; the release that follows does nothing.
            Message::Key(chord) | Message::KeyCaptured(chord)
                if chord.key == "Escape"
                    && matches!(self.drag.gesture, Gesture::Dragging { .. }) =>
            {
                self.drag.gesture = Gesture::Idle;
                self.drag.names.clear();
                return Some(Vec::new());
            }
            // Tab walks the focus ring (RC-080-16).
            Message::Key(chord)
                if self.drag.question.is_some() && super::field_walk::tab(chord).is_some() =>
            {
                return super::field_walk::walk_key(chord);
            }
            // A key a stop of the ring took is not the question's again.
            Message::KeyCaptured(chord)
                if self.drag.question.is_some() && super::field_walk::taken(chord) =>
            {
                return Some(Vec::new());
            }
            Message::Key(chord) | Message::KeyCaptured(chord) if self.drag.question.is_some() => {
                let plain = chord.is_plain();
                return Some(match chord.key.as_str() {
                    "Escape" if plain => self.on_drag(DragMsg::Fetch(false)),
                    "Enter" if plain => self.on_drag(DragMsg::Fetch(true)),
                    _ => Vec::new(),
                });
            }
            _ => {}
        }
        None
    }

    pub(super) fn on_drag(&mut self, message: DragMsg) -> Vec<Effect> {
        match message {
            DragMsg::Moved(at) => {
                self.drag.at = at;
                if let Some((panel, row)) = self.drag.gesture.moved(at) {
                    self.drag.slow.cancel();
                    let (names, unmark) = self.unmark_for_drag(panel, row);
                    let mut effects = Vec::new();
                    if !unmark.is_empty() {
                        effects.push(Effect::Dispatch(panel, unmark));
                    }
                    if names.is_empty() {
                        self.drag.gesture = Gesture::Idle;
                    } else if let Some(own) = self.own_drag(panel, &names) {
                        self.drag.gesture = Gesture::Idle;
                        effects.extend(own);
                    } else {
                        self.drag.names = names;
                    }
                    return effects;
                }
            }
            DragMsg::Released => {
                let Some(from) = self.drag.gesture.release() else {
                    // The release that ends the system's drag of our own entries is no click:
                    // it would move the cursor or clear the marks the drag took. The next press
                    // forgets the drag (`drag_intercept`).
                    if self.drag.own.is_some() {
                        return Vec::new();
                    }
                    return self.click_released();
                };
                let names = std::mem::take(&mut self.drag.names);
                let shift = self.modifiers_held().shift;
                return self.drop_on_panel(from, self.hovered, names, shift);
            }
            DragMsg::Left => {
                if let Gesture::Dragging { panel } = self.drag.gesture
                    && drag_out::AVAILABLE
                {
                    self.drag.gesture = Gesture::Idle;
                    let names = std::mem::take(&mut self.drag.names);
                    return self.drag_out(panel, names);
                }
            }
            DragMsg::Ended {
                panel,
                outcome,
                fetched,
            } => {
                // The system's drag of our own entries: a fetched folder is never one.
                if fetched.is_none()
                    && self
                        .drag
                        .own
                        .as_ref()
                        .is_some_and(|own| own.ended.is_none())
                    && let Some(effects) = self.own_ended(outcome)
                {
                    return effects;
                }
                return self.drag_ended(panel, outcome, fetched);
            }
            DragMsg::FileDropped(path) => {
                let first = self.drag.dropped.is_empty();
                if self.drag.dropped.len() < dropped::MAX_PATHS {
                    self.drag.dropped.push(path);
                } else {
                    self.drag.dropped_over += 1;
                }
                if first {
                    self.drag.dropped_over = 0;
                    let settle = Task::future(tokio::time::sleep(SETTLE))
                        .then(|()| drag_out::pointer())
                        .map(|pointer| wrap(DragMsg::Settled(pointer)));
                    return vec![Effect::Task(settle)];
                }
            }
            DragMsg::FilesDropped(paths) => {
                let drop = |path| self.on_drag(DragMsg::FileDropped(path));
                return paths.into_iter().flat_map(drop).collect();
            }
            DragMsg::Receive(message) => return self.on_receive(message),
            DragMsg::Settled(pointer) => {
                let paths = std::mem::take(&mut self.drag.dropped);
                // A button of a bar under the pointer takes the drop first (RC-100-87).
                if let Some(effects) = self.button_drop(&paths, pointer) {
                    return effects;
                }
                return self.on_drag(DragMsg::Landed { paths, pointer });
            }
            DragMsg::Landed { paths, pointer } => {
                let over = std::mem::take(&mut self.drag.dropped_over);
                let offered = self.take_offer().filter(|_| paths.is_empty());
                if let Some(effects) = self.own_dropped(&paths, pointer) {
                    return effects;
                }
                let across = pointer.map(|pointer| pointer.across);
                let share = self.resize.left_share();
                let panel = dropped::target_panel(across, share, self.maximized())
                    .unwrap_or_else(|| self.hovered.unwrap_or(self.active));
                if let Some(offered) = offered {
                    return self.receive(panel, offered);
                }
                let moving = pointer.map_or(self.modifiers_held().shift, |pointer| pointer.shift);
                return self.copy_in(panel, paths, over, moving);
            }
            DragMsg::Fetch(yes) => {
                if let Some(fetch) = self.drag.question.take()
                    && yes
                {
                    return self.begin_fetch(fetch);
                }
            }
            DragMsg::Session(result) => {
                let mut effects = self.session_made(result);
                effects.extend(self.start_reading());
                return effects;
            }
            DragMsg::Copied { count, cut, ok } => self.copied(count, cut, ok),
            DragMsg::Pasted(files) => return self.pasted(files),
            DragMsg::ClickClears(on) => self.set_click_clears(on),
            DragMsg::RenameDue(turn) => return self.rename_due(turn),
            DragMsg::ClickRenames(on) => self.set_click_renames(on),
            // `App::name_press` made it a click before any layer saw it.
            DragMsg::NamePress(..) => {}
        }
        Vec::new()
    }

    /// The drop of a drag from `from` on panel `to`: on the other panel's file list the copy
    /// dialog (the move dialog with `shift`) opens for the dragged entries, as F5 and F6 open it.
    fn drop_on_panel(
        &mut self,
        from: PanelId,
        to: Option<PanelId>,
        names: Vec<String>,
        shift: bool,
    ) -> Vec<Effect> {
        if names.is_empty() || !self.takes_drop(from, to) {
            return Vec::new();
        }
        let kind = if shift {
            FileDialog::Move
        } else {
            FileDialog::Copy
        };
        let effects = self.open_file_dialog(from, kind);
        if let Some(dialog) = self.file_ops.dialog.as_mut() {
            dialog.take_names(names);
        }
        effects
    }

    /// The drag left the window: local entries go out at once, remote ones are fetched first.
    fn drag_out(&mut self, panel: PanelId, names: Vec<String>) -> Vec<Effect> {
        let folder = self.pane(panel).state.path.clone();
        if names.is_empty() {
            return Vec::new();
        }
        if fetch::remote(&folder) {
            return self.fetch(panel, names, Purpose::Drag);
        }
        let paths = names.iter().map(|name| folder.path.join(name)).collect();
        start_drag(panel, paths, None)
    }

    fn drag_ended(
        &mut self,
        panel: PanelId,
        outcome: DragOutcome,
        fetched: Option<PathBuf>,
    ) -> Vec<Effect> {
        match outcome {
            // The target may have moved the files: the panel is read again. Fetched copies the
            // target may have moved away are not offered again.
            DragOutcome::Ended => {
                if let Some(folder) = fetched {
                    self.drag.fetched.retain(|_, kept| *kept != folder);
                }
                return vec![Effect::Dispatch(
                    panel,
                    vec![Command::Reread { panel: Some(panel) }],
                )];
            }
            // The button came up during the fetch; the copies wait for the next drag.
            DragOutcome::NotHeld if fetched.is_some() => {
                self.info = Some(t!("drag.fetched_hint").to_owned());
            }
            DragOutcome::NotHeld => {}
            DragOutcome::Failed => {
                self.pane_mut(panel).error = Some(t!("drag.failed").to_owned());
            }
        }
        Vec::new()
    }

    /// A drag of the panel's own entries that a button of a bar took (RC-100-87): no panel gets
    /// its drop.
    pub(super) fn forget_own_drag(&mut self) {
        self.drag.own = None;
        self.drag.receiving.forget_offer();
    }
}

/// The drag of `paths` out of the window, from `panel`; nothing where the system has none.
fn start_drag(panel: PanelId, paths: Vec<PathBuf>, fetched: Option<PathBuf>) -> Vec<Effect> {
    drag_out::start(paths)
        .map(|task| {
            Effect::Task(task.map(move |outcome| {
                wrap(DragMsg::Ended {
                    panel,
                    outcome,
                    fetched: fetched.clone(),
                })
            }))
        })
        .into_iter()
        .collect()
}

#[cfg(test)]
#[path = "drag_tests.rs"]
mod tests;
