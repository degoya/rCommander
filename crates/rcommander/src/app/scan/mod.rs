//! The virus check in the window (RC-130-64): "Check for viruses" in the menu, on a right click,
//! in the command palette, on a key or a button, and the window with what the check found.
//!
//! Off as delivered (`scan.enabled`), and then nothing here is offered: no entry, not even a
//! greyed one, only the switch in the settings. A key or a button a person gave it answers in the
//! status line where the switch is. [`known`] holds the switch for whatever draws; the engine
//! refuses on its own (`scan_off`).
//!
//! - `start.rs`: every way in ends in [`App::start_scan`], which hands `scan.files` to the queue;
//!   files on a server or an archive file ask in a small dialog first.
//! - `results.rs`, `actions.rs`: the results window's state, keys and actions. Nothing is deleted by itself:
//!   the recycle bin takes marked rows only, after a question, and leaves a file that changed.
//! - `waiting.rs`: results that ended while a dialog or other results were open, shown after it.
//! - `volume_view.rs`: the job's question before it loads files over a network (RC-130-65).
//! - `start_view.rs`, `view.rs` draw the two, `texts.rs` holds the words. No text calls a file
//!   clean or safe: a scanner that reports nothing has reported nothing.

mod actions;
pub mod known;
mod results;
mod start;
pub mod start_view;
pub mod texts;
pub mod view;
pub mod volume_view;
mod waiting;

use iced::Task;
use rc_engine::{
    Answer, Command, JobId, Outcome, ScanOutcome, ScannerTest,
    settings::{SCAN_CLAMD_ADDRESS_KEY, SCAN_ENABLED_KEY},
};

pub(super) use self::actions::file_url;
pub use self::{
    known::Trial,
    results::{Ask, Fate, Look, ResultsWindow},
    start::StartDialog,
};
use super::{App, Effect, Message, tools::ToolsMsg};
use crate::i18n::t;

/// The two windows' state.
#[derive(Debug, Default)]
pub struct ScanUi {
    /// The results window, while it is open.
    pub results: Option<ResultsWindow>,
    /// The dialog before a check of server files or of an archive, while it is open.
    pub start: Option<StartDialog>,
    /// The finished checks to show once nothing is open over them.
    waiting: waiting::Waiting,
}

/// What the windows' controls and the engine's answers say.
#[derive(Debug, Clone)]
pub enum ScanMsg {
    /// The switch as the engine has it, read at the start and after each change.
    Enabled(bool),
    /// "Test scanner", in the settings or the results window: the only way to a trial.
    Test,
    Tested(Result<ScannerTest, &'static str>),
    /// The start dialog: its checkbox and buttons.
    Archives(bool),
    Start,
    CancelStart,
    /// The answer to a check's question, by its number, before it loads files over a network.
    Load(JobId, u64, bool),
    /// A row clicked, marked, double-clicked.
    Click(usize),
    Mark(usize),
    Open(usize),
    Scroll(isize),
    Viewport(usize),
    HideClear(bool),
    GoTo,
    /// "To recycle bin..." asks; yes looks at the marked files again.
    AskTrash,
    Trash,
    /// What the marked rows of the check numbered so are now.
    Looked(JobId, Vec<(usize, Look)>),
    /// "Save report..." shows the path field; "Save" writes the file.
    AskSave,
    SavePath(String),
    Save,
    Saved(Result<String, &'static str>),
    /// The question or the path field goes.
    Dismiss,
    Close,
}

pub fn wrap(message: ScanMsg) -> Message {
    Message::Tools(ToolsMsg::Scan(message))
}

/// Whether a change of the setting `key` changes what the window offers of the check.
pub fn concerns(key: &str) -> bool {
    [SCAN_ENABLED_KEY, SCAN_CLAMD_ADDRESS_KEY].contains(&key)
}

impl App {
    pub(in crate::app) fn on_scan(&mut self, message: ScanMsg) -> Vec<Effect> {
        match message {
            ScanMsg::Enabled(on) => self.scan_enabled_read(on),
            ScanMsg::Test => self.test_scanner(),
            ScanMsg::Tested(answer) => {
                // The switch or the address changed meanwhile: the trial is of something else.
                if known::trial() == Trial::Running {
                    known::set_trial(match answer {
                        Ok(test) => Trial::Done(test),
                        Err(code) => Trial::Refused(code),
                    });
                }
                Vec::new()
            }
            ScanMsg::Archives(_) | ScanMsg::Start | ScanMsg::CancelStart => {
                self.on_scan_start(&message)
            }
            ScanMsg::Load(job, question, load) => {
                self.answer(job, question, Answer::ScanVolume { load })
            }
            message => self.on_scan_results(message),
        }
    }

    /// `scan.enabled` or the scanner's address was stored: a trial no longer holds, and the
    /// switch is read again.
    pub(in crate::app) fn scan_setting_changed(&mut self) -> Vec<Effect> {
        known::set_trial(Trial::Untried);
        vec![Effect::Task(self.scan_enabled_task())]
    }

    /// Reads the switch; at the start and after each change.
    pub(in crate::app) fn scan_enabled_task(&self) -> Task<Message> {
        let engine = self.engine.clone();
        Task::perform(async move { engine.scan_enabled().await }, |on| {
            wrap(ScanMsg::Enabled(on))
        })
    }

    /// The entries come or go at once, the system's menu too. Switched off, an open start dialog
    /// closes with the line a key gets; the results window stays.
    fn scan_enabled_read(&mut self, on: bool) -> Vec<Effect> {
        if known::on() == on {
            return Vec::new();
        }
        known::set_on(on);
        if !on && self.tools.scan.start.take().is_some() {
            self.info = Some(t!("scan.off").to_owned());
        }
        vec![Effect::Task(self.refill_menu_bar())]
    }

    fn test_scanner(&mut self) -> Vec<Effect> {
        if !known::on() || known::trial() == Trial::Running {
            return Vec::new();
        }
        known::set_trial(Trial::Running);
        let engine = self.engine.clone();
        let test = async move {
            match engine.dispatch(Command::TestScanner {}).await {
                Ok(Outcome::Scan(outcome)) => match *outcome {
                    ScanOutcome::Tested(test) => Ok(test),
                    ScanOutcome::ReportSaved { .. } => Err("unsupported"),
                },
                Ok(_) => Err("unsupported"),
                Err(error) => Err(error.code()),
            }
        };
        vec![Effect::Task(Task::perform(test, |answer| {
            wrap(ScanMsg::Tested(answer))
        }))]
    }
}

#[cfg(test)]
#[path = "scan_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "results_tests.rs"]
mod results_tests;
