//! The file operations of the function keys (RC-010-07), after Total Commander: F5 copies and F6
//! moves from the active panel into the other one - `*.*` after the folder, a mask such as
//! `*.bak` renames (RC-110-04) -, Shift+F5 copies beside the file, Shift+F6 renames in the list
//! (several selected entries in a dialog with a mask), F7 makes a folder, F8 and Delete delete
//! (recycle bin; with Shift for good), Shift+F4 makes a text file; F3 and F4 open other programs.
//!
//! Every key runs a registry command. The dialog keys run `ops.dialog`, which the engine
//! announces ([`rc_engine::EngineEvent::FileDialog`]); the dialog opens here (`dialog.rs`), and
//! OK runs the operation's own command - `ops.copy_to`, `ops.move_to`, `ops.mkdir`,
//! `ops.delete`, `file.open_external`. A job the window started is followed (`jobs.rs`): its
//! progress in a compact window or the background bar, its questions - a conflict, a failing
//! file - in a dialog that answers through `ops.answer`, and when it is over both panels are read
//! again (`run.rs`). Drawing is `view.rs` - in windows of their own `window.rs` (RC-080-23) -,
//! the function-key bar `fkey_bar.rs`, the background bar `strip.rs`.

mod device_hint;
mod dialog;
mod fkey_bar;
mod folders;
mod ignored;
mod jobs;
mod last_copies;
mod pace;
mod question;
mod resync;
mod run;
mod strip;
mod submit;
mod totals;
mod view;
mod window;

use iced::keyboard::Modifiers;
use rc_engine::{
    Answer, Chord, Command, ConflictChoice, ErrorChoice, FileDialog, JobId, PanelId, check_name,
};

pub use self::dialog::{Dialog, FollowUp, InlineRename, MkdirPrefill, Preset};
use self::jobs::Jobs;
pub use self::strip::concerns as settings_concern;
pub use self::submit::{Submit, Submitted};
pub(in crate::app) use self::view::duration;
pub(in crate::app) use self::window::dialog_window;
use super::{App, Effect, Message};

/// The id of the open dialog's text field.
pub(in crate::app) const FIELD_ID: &str = "rcommander.file_ops.field";
/// The answer a job's question opens with the ring on, which loses nothing (RC-120-85).
pub(in crate::app) const SAFE_ID: &str = "rcommander.ops.question.safe";
/// The id of the rename editor in the list.
const RENAME_ID: &str = "rcommander.file_ops.rename";
/// The id of the "rename to" field of the conflict dialog.
const PROPOSAL_ID: &str = "rcommander.file_ops.proposal";

/// The file operations' part of the window.
#[derive(Debug, Default)]
pub struct FileOps {
    /// The open dialog of F5, Shift+F5, F6, F7, F8 or Shift+F4.
    pub dialog: Option<Dialog>,
    /// Shift+F6's editor in the list.
    pub rename: Option<InlineRename>,
    pub jobs: Jobs,
    /// The modifiers held: the function-key bar shows what they make of each key.
    modifiers: Modifiers,
    /// The function-key bar is switched off in the settings.
    pub hide_bar: bool,
    /// The background bar lists its jobs, not only how many there are.
    pub expanded: bool,
    /// How many jobs the background bar lists (`queue.strip_rows`); `None` before it is read.
    pub strip_rows: Option<usize>,
    /// The background bar's jobs, the queue window's order (RC-010-25, `strip.rs`).
    pub bar: Vec<rc_engine::QueueEntry>,
    /// When the queue was read last (RC-120-88).
    pub paced: super::queue_window::Paced,
    /// `queue.show_at_once` is off: the queue window lists the queue's lists alone.
    pub hide_at_once: bool,
    /// `queue.total_speed` off: the queue window shows the selected job's speed alone.
    pub hide_total_speed: bool,
    /// `queue.hide_single_lane`: the queue window leaves out a lane column all its jobs share.
    pub hide_single_lane: bool,
    /// How many commands are on their way to the queue: they name their files by the panel.
    pub submitting: usize,
    /// The queue list F2 put a copy or move into last (RC-010-15).
    pub queue_target: rc_engine::QueueListId,
    /// `checksum.enter_verifies` is off: Enter opens a checksum file as any other (RC-020-10).
    pub enter_opens_checksums: bool,
    /// What F7 offers: the name under the cursor, without a file's extension, or nothing.
    pub mkdir_prefill: MkdirPrefill,
    /// `rename.selection_dialog` is off: Shift+F6 always edits in the list (RC-110-04).
    pub rename_inline: bool,
    /// `panels.device_transfer_hint` is off: no panel says that a device takes a transfer.
    pub hide_device_hint: bool,
    /// The jobs whose archive password was answered, until they take it: no second prompt.
    pub passwords_answered: Vec<JobId>,
    /// The jobs ended after missed events whose `Finished` may still arrive (`resync.rs`).
    pub ended_unheard: Vec<JobId>,
}

impl FileOps {
    /// Whether a dialog has the keys and the clicks: an input dialog, a question, the progress
    /// window.
    pub fn modal(&self) -> bool {
        self.dialog.is_some() || self.jobs.asking().is_some() || self.jobs.foreground().is_some()
    }
}

#[derive(Debug, Clone)]
pub enum FileOpsMsg {
    /// The text of the open dialog changed.
    Input(String),
    Preset(Preset),
    Verify(bool),
    KeepAttributes(bool),
    /// The queue list F2 puts the job into.
    QueueList(rc_engine::QueueListId),
    /// OK, or "Queue" (`background`): the dialog's command runs.
    Start {
        background: bool,
    },
    /// "Delete anyway": the answer to the question about the last copies.
    DeleteAnyway,
    /// Cancel in a dialog.
    Close,
    RenameInput(String),
    /// Enter in the rename editor.
    RenameSubmit,
    /// The engine took a job, or refused it.
    Submitted(Box<Submitted>),
    Pause(JobId),
    Resume(JobId),
    Abort(JobId),
    /// The job's progress window goes into the background bar, or comes back.
    Background(JobId),
    Foreground(JobId),
    /// The background bar lists the jobs, or only counts them.
    Expand(bool),
    /// Pause all, Resume all or Cancel all in the background bar.
    All(strip::All),
    /// The answer to a target that exists: to the job's question of that number
    /// ([`rc_engine::JobSnapshot::asked`]) and no other.
    Conflict {
        job: JobId,
        question: u64,
        choice: ConflictChoice,
        for_all: bool,
    },
    ProposalInput(JobId, String),
    /// "Rename to" with the edited name, for the job's question of that number.
    RenameTo(JobId, u64),
    /// The answer to a failing file; `all` skips every later one without asking.
    Error {
        job: JobId,
        question: u64,
        choice: ErrorChoice,
        all: bool,
    },
    /// The keyboard's modifiers changed.
    Modifiers(Modifiers),
    /// A click on the function-key bar: the key's command.
    Key(Box<Command>),
    /// The function-key bar, F7's name, the background bar's rows and whether the queue window
    /// lists the jobs run at once, as stored.
    Settings(strip::Stored),
    /// "Compare" in the conflict dialog: the source and the target in the diff window, the
    /// question still open (RC-020-04).
    Compare(JobId),
    /// The delete question's `names` hold `count` entries the ignore list hides (RC-100-92).
    Ignored {
        names: Vec<String>,
        count: u64,
    },
}

fn wrap(message: FileOpsMsg) -> Message {
    Message::FileOps(message)
}

/// Gives the field `id` the keys, with the characters from and to `select` selected (all of
/// them when `None`), so typing replaces them.
fn focus(id: &'static str, select: Option<(usize, usize)>) -> Effect {
    Effect::Task(window::focus_task(id, select))
}

impl App {
    /// While a dialog of the file operations is open it has the keys - Escape closes it, Enter
    /// (one the field has not used already) confirms it - and clicks reach no panel; the
    /// rename editor has the keys too. `None` for a message the file operations do not take.
    pub(super) fn file_ops_intercept(&mut self, message: &Message) -> Option<Vec<Effect>> {
        if self.archive.is_some() {
            // The password prompt of an unpacking job lies over its progress window.
            return None;
        }
        let ops = &self.file_ops;
        let (chord, captured) = match message {
            Message::Key(chord) => (chord, false),
            Message::KeyCaptured(chord) => (chord, true),
            Message::Press if ops.modal() => return Some(Vec::new()),
            _ => return None,
        };
        let plain = chord.is_plain();
        let key = |name: &str| plain && chord.key == name;
        // Tab and Shift+Tab walk the focus ring of the question, the dialog or the progress
        // window (RC-080-16).
        if !captured
            && ops.modal()
            && let Some(effects) = super::field_walk::walk_key(chord)
        {
            return Some(effects);
        }
        // In its window of its own the question leaves the keys to the dialog's or the progress
        // window while that has the keyboard (RC-080-23).
        if let Some(job) = ops.jobs.asking().filter(|_| self.job_question_has_keys()) {
            // A question waits for one of its buttons; Escape is its Cancel (RC-080-15).
            return Some(match question::cancel(job).filter(|_| key("Escape")) {
                Some(cancel) => self.apply(cancel),
                None => Vec::new(),
            });
        }
        if let Some(dialog) = &ops.dialog {
            // Cancel is the default of the question about the last copies (RC-130-53).
            let cancels = dialog.last_copies.is_some() && key("Enter") && !captured;
            return Some(if key("Escape") || cancels {
                self.file_ops.dialog = None;
                Vec::new()
            } else if key("F2") && dialog.queues() {
                // Total Commander's F2 in the copy dialog: into the queue, behind the others.
                self.start(true)
            } else if key("Enter") && !captured {
                self.start(false)
            } else {
                Vec::new()
            });
        }
        if let Some(job) = ops.jobs.foreground().map(jobs::Tracked::id) {
            // F2 as in the copy dialog: the job goes on behind the window (RC-010-26).
            if key("Escape") || key("F2") {
                self.file_ops.jobs.set_foreground(job, false);
            }
            return Some(Vec::new());
        }
        ops.rename.as_ref()?;
        Some(if key("Escape") {
            self.file_ops.rename = None;
            Vec::new()
        } else if key("Enter") && !captured {
            self.rename_submit()
        } else {
            Vec::new()
        })
    }

    /// `ops.dialog` was dispatched: the dialog opens over the window, the rename editor in the
    /// list (into or inside an archive the archive's, RC-110-05). Nothing opens over another
    /// dialog or where there is nothing to work on.
    pub(super) fn open_file_dialog(&mut self, panel: PanelId, kind: FileDialog) -> Vec<Effect> {
        if self.file_ops.modal() || self.file_ops.rename.is_some() {
            return Vec::new();
        }
        if let Some(effects) = self.archive_route(panel, kind) {
            return effects;
        }
        let pane = self.pane(panel);
        let (state, on_parent) = (pane.state.clone(), pane.on_parent());
        // Shift+F6 on several selected entries is a dialog with a mask (RC-110-04,
        // `rename.selection_dialog`); else the name is edited in the list.
        let inline = self.file_ops.rename_inline || state.selection.len() < 2;
        if kind == FileDialog::Rename && inline {
            return self.open_inline_rename(panel);
        }
        let other = self.target_text(&state.path, &self.pane(panel.other()).state.path);
        self.file_ops.dialog = Dialog::open(kind, panel, &state, on_parent, &other);
        if let Some(dialog) = &mut self.file_ops.dialog {
            dialog.offer_lists(self.engine.ops().lists(), self.file_ops.queue_target);
            dialog.prefill(self.file_ops.mkdir_prefill, &state, on_parent);
            dialog.no_bin =
                kind == FileDialog::Delete && self.engine.lacks_recycle_bin(&state.path);
        }
        match &self.file_ops.dialog {
            Some(dialog) if dialog.has_field() => vec![focus(FIELD_ID, dialog.selection())],
            Some(dialog) => Vec::from_iter(ignored::counting(self.engine.clone(), dialog)),
            None => Vec::new(),
        }
    }

    /// Shift+F6's editor on the entry under the cursor of `panel`, in the list; also a slow
    /// second click on its name (RC-120-03). Nothing over another dialog or on `..`.
    pub(super) fn open_inline_rename(&mut self, panel: PanelId) -> Vec<Effect> {
        if self.file_ops.modal() || self.file_ops.rename.is_some() {
            return Vec::new();
        }
        let pane = self.pane(panel);
        self.file_ops.rename = InlineRename::open(panel, &pane.state, pane.on_parent());
        match &self.file_ops.rename {
            Some(rename) => vec![focus(RENAME_ID, Some((0, rename.selected)))],
            None => Vec::new(),
        }
    }

    /// A message of the file operations.
    pub(super) fn on_file_ops(&mut self, message: FileOpsMsg) -> Vec<Effect> {
        match message {
            FileOpsMsg::Input(text) => {
                if let Some(dialog) = &mut self.file_ops.dialog {
                    dialog.text = text;
                    dialog.error = None;
                }
            }
            FileOpsMsg::Preset(preset) => {
                if let Some(dialog) = &mut self.file_ops.dialog {
                    dialog.preset = preset;
                }
            }
            FileOpsMsg::Verify(on) => {
                if let Some(dialog) = &mut self.file_ops.dialog {
                    dialog.verify = on;
                }
            }
            FileOpsMsg::KeepAttributes(on) => {
                if let Some(dialog) = &mut self.file_ops.dialog {
                    dialog.keep_attributes = on;
                }
            }
            FileOpsMsg::QueueList(list) => {
                if let Some(dialog) = &mut self.file_ops.dialog {
                    dialog.queue = list;
                }
            }
            FileOpsMsg::Start { background } => return self.start(background),
            FileOpsMsg::DeleteAnyway => return self.delete_anyway(),
            FileOpsMsg::Close => self.file_ops.dialog = None,
            FileOpsMsg::RenameInput(text) => {
                if let Some(rename) = &mut self.file_ops.rename {
                    rename.text = text;
                }
            }
            FileOpsMsg::RenameSubmit => return self.rename_submit(),
            FileOpsMsg::Submitted(submitted) => {
                self.file_ops.submitting = self.file_ops.submitting.saturating_sub(1);
                return self.submitted(*submitted);
            }
            FileOpsMsg::Pause(job) => return self.steer_all(job, |job| Command::OpsPause { job }),
            FileOpsMsg::Resume(job) => {
                return self.steer_all(job, |job| Command::OpsResume { job });
            }
            FileOpsMsg::Abort(job) => return self.steer_all(job, |job| Command::OpsCancel { job }),
            FileOpsMsg::Background(job) => self.file_ops.jobs.set_foreground(job, false),
            FileOpsMsg::Foreground(job) => self.file_ops.jobs.set_foreground(job, true),
            FileOpsMsg::Expand(open) => self.file_ops.expanded = open,
            FileOpsMsg::All(all) => return self.steer_background(all),
            FileOpsMsg::Conflict {
                job,
                question,
                choice,
                for_all,
            } => return self.answer(job, question, Answer::Conflict { choice, for_all }),
            FileOpsMsg::ProposalInput(job, text) => {
                if let Some(tracked) = self.file_ops.jobs.get_mut(job) {
                    tracked.rename_to = text;
                    tracked.note = None;
                }
            }
            FileOpsMsg::RenameTo(job, question) => return self.rename_to(job, question),
            FileOpsMsg::Error {
                job,
                question,
                choice,
                all,
            } => {
                if all && self.waits_on(job, question) {
                    self.file_ops.jobs.skip_errors(job);
                }
                return self.answer(job, question, Answer::Error { choice });
            }
            FileOpsMsg::Modifiers(modifiers) => {
                self.file_ops.modifiers = modifiers;
                return self.follow_layout();
            }
            FileOpsMsg::Key(command) => {
                let active = self.active;
                return self
                    .pane_mut(active)
                    .through_parent_row(*command)
                    .map(|command| Effect::Dispatch(active, vec![command]))
                    .into_iter()
                    .collect();
            }
            FileOpsMsg::Settings(settings) => {
                self.file_ops.hide_bar = !settings.bar;
                self.file_ops.mkdir_prefill =
                    MkdirPrefill::from_settings(settings.prefill, settings.prefill_stem);
                self.file_ops.rename_inline = !settings.selection_dialog;
                self.file_ops.strip_rows = Some(settings.rows);
                self.file_ops.hide_at_once = !settings.at_once;
                self.file_ops.hide_total_speed = !settings.total_speed;
                self.file_ops.hide_single_lane = settings.hide_single_lane;
                self.file_ops.hide_device_hint = !settings.device_hint;
                self.show_device_hints();
                self.refresh_queue_window();
            }
            FileOpsMsg::Compare(job) => return self.compare_question(job),
            FileOpsMsg::Ignored { names, count } => self.ignored_counted(&names, count),
        }
        Vec::new()
    }

    /// Runs `command` for job `job`.
    fn steer(&self, job: JobId, command: Command) -> Vec<Effect> {
        let panel = self
            .file_ops
            .jobs
            .get(job)
            .map_or(self.active, |tracked| tracked.panel);
        vec![Effect::Dispatch(panel, vec![command])]
    }

    /// Whether job `job` waits on its question `number`.
    fn waits_on(&self, job: JobId, number: u64) -> bool {
        let tracked = self.file_ops.jobs.get(job);
        tracked.is_some_and(|tracked| tracked.asks(number))
    }

    /// Answers the question `number` of job `job`; nothing when the job asks another one by now.
    pub(super) fn answer(&self, job: JobId, number: u64, answer: Answer) -> Vec<Effect> {
        if !self.waits_on(job, number) {
            return Vec::new();
        }
        let question = Some(number);
        self.steer(
            job,
            Command::OpsAnswer {
                job,
                question,
                answer,
            },
        )
    }

    /// "Rename to" in the conflict dialog: the edited name, checked here first so a typo keeps
    /// the dialog with its reason.
    fn rename_to(&mut self, job: JobId, question: u64) -> Vec<Effect> {
        let tracked = self.file_ops.jobs.get_mut(job);
        let Some(tracked) = tracked.filter(|tracked| tracked.asks(question)) else {
            return Vec::new();
        };
        let name = tracked.rename_to.trim().to_owned();
        if let Err(error) = check_name(&name) {
            tracked.note = Some(error.code());
            return vec![focus(PROPOSAL_ID, None)];
        }
        self.answer(job, question, Answer::RenameTo { name })
    }

    /// The modifiers held, for the function-key bar and a drop (Shift moves).
    pub(super) fn modifiers_held(&self) -> Chord {
        let modifiers = self.file_ops.modifiers;
        Chord {
            key: String::new(),
            ctrl: modifiers.control(),
            shift: modifiers.shift(),
            alt: modifiers.alt(),
            physical: None,
        }
    }
}

#[cfg(test)]
#[path = "file_ops/folder_tests.rs"]
mod folder_tests;
#[cfg(test)]
#[path = "file_ops/local_target_tests.rs"]
mod local_target_tests;
#[cfg(test)]
#[path = "file_ops/moved_tests.rs"]
mod moved_tests;
#[cfg(test)]
#[path = "file_ops/rename_field_tests.rs"]
mod rename_field_tests;
#[cfg(test)]
#[path = "file_ops_tests.rs"]
mod tests;
