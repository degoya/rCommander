//! Virtual files dropped onto a panel or pasted into it (RC-130-97, `platform/virtual_files.rs`):
//! another program holds their bytes, so they are read first, into the session's temporary folder
//! (`temp.rs`), and then moved to the panel's folder by the queue - with its progress window, its
//! conflict questions and its way to a server, like every other file dropped here.
//!
//! Reading takes as long as the other program does. It runs on a thread of its own; the status bar
//! counts, Escape or a click there stops it. One transfer at a time. The folder is the one the
//! panel showed at the drop: the files go there even when the panel has moved on since.
//!
//! Files from the internet, and those the other program says nothing about, are marked as such, as a
//! file fetched from a server is (`rc_ops::zone`): Windows asks before a program among them starts.

use std::{path::Path, sync::Arc, time::Duration};

use iced::{
    Element, Subscription, Task,
    futures::channel::oneshot,
    widget::{Space, mouse_area, text},
};
use rc_engine::{Chord, Command, JobOptions, PanelId, PanelView, VfsPath, file_zone};
use rc_vfs::BackendId;

use super::{DragMsg, dropped, temp, wrap};
use crate::{
    app::{
        App, Effect, Message,
        file_ops::{FollowUp, Submit},
    },
    i18n::{error_text, t},
    platform::{
        drag_out::Pointer,
        virtual_files::{
            Offered,
            store::{Progress, StoreError, Stored, store},
        },
    },
    theme::{self, Tokens, fit::label_or_glyph},
};

/// How often the count in the status bar is drawn anew, and files that wait for an open dialog
/// are tried again.
const TICK: Duration = Duration::from_millis(250);

/// `URLZONE_UNTRUSTED`.
const RESTRICTED: u32 = 4;

/// The one transfer.
#[derive(Debug)]
pub struct Receive {
    number: u64,
    panel: PanelId,
    /// The folder the panel showed at the drop.
    target: VfsPath,
    progress: Arc<Progress>,
    step: Step,
}

#[derive(Debug)]
enum Step {
    /// The session's temporary folder is being made.
    Folder(Offered),
    /// The thread reads.
    Reading,
    /// The files wait until no dialog is open.
    Waiting(Stored),
}

impl Drop for Receive {
    fn drop(&mut self) {
        // The thread removes what it wrote; nobody waits for a program that hangs.
        self.progress.cancel();
    }
}

/// The drop part's state for virtual files.
#[derive(Debug, Default)]
pub struct Receiving {
    /// Dropped, until the place of the drop is known.
    offered: Option<Offered>,
    now: Option<Receive>,
    count: u64,
}

impl Receiving {
    pub(super) fn forget_offer(&mut self) {
        self.offered = None;
    }

    pub(super) fn stop(&mut self) {
        self.now = None;
    }
}

/// What the thread of a transfer answers with.
type Answer = oneshot::Receiver<Result<Stored, StoreError>>;

#[derive(Debug, Clone)]
pub enum ReceiveMsg {
    /// Another program dropped virtual files onto the window.
    Offered(Offered),
    /// Where the pointer stood.
    Placed(Option<Pointer>),
    /// The transfer of this number is over.
    Read(u64, Result<Stored, StoreError>),
    Tick,
    Cancel,
}

fn send(message: ReceiveMsg) -> Message {
    wrap(DragMsg::Receive(message))
}

impl App {
    pub(super) fn on_receive(&mut self, message: ReceiveMsg) -> Vec<Effect> {
        match message {
            ReceiveMsg::Offered(offered) => {
                self.drag.receiving.offered = Some(offered);
                let place = crate::platform::drag_out::pointer()
                    .map(|pointer| send(ReceiveMsg::Placed(pointer)));
                vec![Effect::Task(place)]
            }
            // A bar under the pointer takes files with paths only and says so (RC-100-87).
            ReceiveMsg::Placed(pointer) => match self.button_drop(&[], pointer) {
                Some(effects) => effects,
                None => self.on_drag(DragMsg::Landed {
                    paths: Vec::new(),
                    pointer,
                }),
            },
            ReceiveMsg::Read(number, result) => self.received(number, result),
            ReceiveMsg::Tick => self.deliver(),
            ReceiveMsg::Cancel => {
                if self.drag.receiving.now.take().is_some() {
                    self.info = Some(t!("receive.cancelled").to_owned());
                }
                Vec::new()
            }
        }
    }

    /// The virtual files dropped last, once the drop's place is known.
    pub(super) fn take_offer(&mut self) -> Option<Offered> {
        self.drag.receiving.offered.take()
    }

    /// Escape in a panel stops the transfer.
    pub(in crate::app) fn receive_escape(&mut self, chord: &Chord) -> Option<Vec<Effect>> {
        (chord.is_plain() && chord.key == "Escape" && self.drag.receiving.now.is_some())
            .then(|| self.on_receive(ReceiveMsg::Cancel))
    }

    /// Reads the files of `offered` for the folder `panel` shows. What a copy there would be
    /// refused for is said now, not after the reading.
    pub(super) fn receive(&mut self, panel: PanelId, offered: Offered) -> Vec<Effect> {
        let target = self.pane(panel).state.path.clone();
        let refusal = if self.drag.receiving.now.is_some() {
            Some(t!("receive.busy").to_owned())
        } else if self.file_ops.modal() || self.drag.question.is_some() {
            Some(t!("drop.busy").to_owned())
        } else if self.pane(panel).state.view != PanelView::Files {
            Some(t!("drop.files_only").to_owned())
        } else if matches!(target.backend, BackendId::Archive { .. }) {
            Some(error_text("archive_read_only"))
        } else if target.backend != BackendId::Local && !self.is_local(panel.other()) {
            Some(t!("drop.needs_local").to_owned())
        } else {
            None
        };
        if let Some(refusal) = refusal {
            self.pane_mut(panel).error = Some(refusal);
            return Vec::new();
        }
        let receiving = &mut self.drag.receiving;
        receiving.count += 1;
        receiving.now = Some(Receive {
            number: receiving.count,
            panel,
            target,
            progress: Arc::default(),
            step: Step::Folder(offered),
        });
        if self.drag.temp.session().is_some() {
            return self.start_reading();
        }
        let make = Task::perform(temp::make_session_off_thread(), |result| {
            wrap(DragMsg::Session(result))
        });
        vec![Effect::Task(make)]
    }

    fn is_local(&self, panel: PanelId) -> bool {
        self.pane(panel).state.path.backend == BackendId::Local
    }

    /// The session folder is there, or could not be made: a transfer waiting for it starts.
    pub(super) fn start_reading(&mut self) -> Vec<Effect> {
        let Some((number, read)) = self.begin_reading() else {
            return Vec::new();
        };
        // Without an answer the thread did not start, or died.
        let read = Task::perform(read, move |answer| {
            let result = answer.unwrap_or(Err(StoreError::NoList));
            send(ReceiveMsg::Read(number, result))
        });
        vec![Effect::Task(read)]
    }

    /// Starts the thread of a transfer that waits for its folder: its number, and its answer.
    fn begin_reading(&mut self) -> Option<(u64, Answer)> {
        let now = self.drag.receiving.now.as_mut()?;
        let Step::Folder(offered) = &now.step else {
            return None;
        };
        let offered = offered.clone();
        let Some(folder) = self.drag.temp.next_folder() else {
            let panel = now.panel;
            self.drag.receiving.stop();
            self.pane_mut(panel).error = Some(t!("receive.no_temp").to_owned());
            return None;
        };
        now.step = Step::Reading;
        let (number, progress) = (now.number, Arc::clone(&now.progress));
        let (done, read) = oneshot::channel();
        // A thread of its own, not the runtime's: a program that hangs holds up nothing else,
        // the end of rCommander included.
        let started = std::thread::Builder::new()
            .name("virtual-files".to_owned())
            .spawn(move || {
                // The window may have gone.
                let _ = done.send(read_offer(&offered, &folder, &progress));
            });
        if let Err(error) = started {
            tracing::warn!(%error, "the thread for dropped files did not start");
        }
        Some((number, read))
    }

    fn received(&mut self, number: u64, result: Result<Stored, StoreError>) -> Vec<Effect> {
        // One cancelled meanwhile: its files go with the session's folder.
        let Some(now) = self
            .drag
            .receiving
            .now
            .as_mut()
            .filter(|now| now.number == number)
        else {
            return Vec::new();
        };
        let panel = now.panel;
        let error = match result {
            Ok(stored) if !stored.paths.is_empty() => {
                now.step = Step::Waiting(stored);
                return self.deliver();
            }
            Ok(_) => t!("receive.nothing").to_owned(),
            Err(error) => failure(&error),
        };
        self.drag.receiving.stop();
        self.pane_mut(panel).error = Some(error);
        Vec::new()
    }

    /// Hands files that were read to the queue, unless a dialog is open; then the next tick does.
    fn deliver(&mut self) -> Vec<Effect> {
        if self.file_ops.modal() || self.drag.question.is_some() {
            return Vec::new();
        }
        let waits = |now: &mut Receive| matches!(now.step, Step::Waiting(_));
        let Some(mut now) = self.drag.receiving.now.take_if(waits) else {
            return Vec::new();
        };
        let Step::Waiting(Stored { paths, refused }) =
            std::mem::replace(&mut now.step, Step::Reading)
        else {
            return Vec::new();
        };
        let shows = |app: &Self, panel: PanelId| {
            let state = &app.pane(panel).state;
            state.path == now.target && state.view == PanelView::Files
        };
        let panels = [now.panel, now.panel.other()];
        // The way of every drop, while a panel shows the folder: the panels may have swapped.
        if let Some(panel) = panels.into_iter().find(|&panel| {
            shows(self, panel)
                && (now.target.backend == BackendId::Local || self.is_local(panel.other()))
        }) {
            return self.copy_in(panel, paths, refused, true);
        }
        if refused > 0 {
            self.info = Some(t!("drop.refused", count = refused));
        }
        // A local folder can be named from any panel that shows a local one.
        let via = panels.into_iter().find(|&panel| self.is_local(panel));
        if let Some(via) = via.filter(|_| now.target.backend == BackendId::Local) {
            return vec![Effect::Ops(Submit {
                panel: via,
                command: Command::OpsMoveTo {
                    panel: Some(via),
                    sources: paths
                        .iter()
                        .map(|path| path.display().to_string())
                        .collect(),
                    target: dropped::into_folder(&now.target.path),
                    options: JobOptions::default(),
                    queue: None,
                },
                follow: FollowUp::Refresh,
                background: false,
                folders: Vec::new(),
            })];
        }
        self.pane_mut(now.panel).error = Some(t!("receive.folder_left").to_owned());
        if let Some(folder) = paths.first().and_then(|path| path.parent()) {
            let removed = temp::remove_off_thread(folder.to_path_buf());
            return vec![Effect::Task(Task::future(removed).discard())];
        }
        Vec::new()
    }

    /// Redraws the count while a transfer goes on.
    pub(in crate::app) fn receive_tick(&self) -> Option<Subscription<Message>> {
        self.drag
            .receiving
            .now
            .as_ref()
            .map(|_| iced::time::every(TICK).map(|_| send(ReceiveMsg::Tick)))
    }

    /// "Receiving 3 of 120 files (45 MiB) - Cancel" in the status bar; a click cancels.
    pub(in crate::app) fn receive_status(&self, tokens: &'static Tokens) -> Element<'_, Message> {
        let Some(now) = &self.drag.receiving.now else {
            return Space::new().into();
        };
        let face = label_or_glyph(status_text(&now.progress))
            .size(theme::STATUS_SIZE)
            .color(tokens.text_secondary)
            .wrapping(text::Wrapping::None);
        // focus-ring: pointer only (the status bar is no dialog; Escape cancels from the keyboard)
        mouse_area(face).on_press(send(ReceiveMsg::Cancel)).into()
    }
}

/// On the transfer's thread: opens the source, stores its files, lets go of it.
fn read_offer(
    offered: &Offered,
    folder: &Path,
    progress: &Arc<Progress>,
) -> Result<Stored, StoreError> {
    let source = offered.open().ok_or(StoreError::NoList)?;
    let mark = mark_for(source.zone());
    let stored = store(source.as_ref(), folder, progress, &|file: &Path| {
        // A disk without streams costs the mark, never the file.
        if let Some(zone) = &mark
            && let Err(error) = file_zone::mark(file, zone)
        {
            tracing::debug!(%error, "a dropped file was not marked as from the internet");
        }
    });
    source.finish(stored.is_ok());
    stored
}

/// The mark for files of the zone a source states: none for this machine, the intranet and trusted
/// sites. Everything else, a source that says nothing first, is the internet's at least.
fn mark_for(stated: Option<u32>) -> Option<file_zone::Zone> {
    let mut zone = file_zone::Zone::internet(None);
    match stated {
        Some(id) if id < file_zone::INTERNET => return None,
        Some(RESTRICTED) => zone.id = RESTRICTED,
        _ => {}
    }
    Some(zone)
}

fn status_text(progress: &Progress) -> String {
    match progress.now() {
        (_, 0, _) => t!("receive.starting").to_owned(),
        (done, of, bytes) => t!(
            "receive.status",
            done = done,
            of = of,
            size = crate::format::size(bytes)
        ),
    }
}

/// What a failed transfer says in the panel.
fn failure(error: &StoreError) -> String {
    match error {
        StoreError::Cancelled => t!("receive.cancelled").to_owned(),
        StoreError::NoList => t!("receive.no_list").to_owned(),
        StoreError::TooMany => t!(
            "receive.too_many",
            limit = crate::platform::virtual_files::MAX_ITEMS
        ),
        StoreError::Source(name) => t!("receive.source_failed", name = name),
        StoreError::TooLarge(name) => t!(
            "receive.mail_too_large",
            name = name,
            limit = crate::format::size(crate::platform::virtual_files::mail::MAX_MAIL)
        ),
        StoreError::Size(name) => t!("receive.wrong_size", name = name),
        StoreError::Folder(code) => t!("receive.not_written", error = error_text(code)),
    }
}

/// The main window's drops as messages, where the platform's own target takes them.
pub fn drops() -> Task<Message> {
    use crate::platform::virtual_files::{self, Dropped};
    virtual_files::drops().map(|dropped| match dropped {
        Dropped::Files(paths) => wrap(DragMsg::FilesDropped(paths)),
        Dropped::Virtual(offered) => send(ReceiveMsg::Offered(offered)),
    })
}

/// The virtual files on the clipboard as a drop on `panel`, if it holds any.
pub(super) fn pasted(app: &mut App, panel: PanelId) -> Option<Vec<Effect>> {
    let offered = crate::platform::virtual_files::on_clipboard()?;
    Some(app.receive(panel, offered))
}

#[cfg(test)]
#[path = "receive_tests.rs"]
mod tests;
