//! The window of a job's question - a conflict, an error (RC-120-70): owned by the window it would
//! hide behind and locking it while it is open, as a small question's is (`question_window.rs`).
//! That is the front modal dialog's window while one is open - the progress window of the job in
//! the foreground -, else the main window, for a job in the background.
//!
//! The progress window is made for each job, the question's is taken back hidden, so the question
//! is often shown first: once the window that shall own it is shown, the question's is given to it
//! in place and comes to the front again ([`App::job_question_in_front`]). Before its owner closes
//! it goes to the next one, and before it is hidden to the main window: Windows destroys an owned
//! window with its owner.

use iced::{Task, window};

use crate::{
    app::{App, Message},
    platform,
};

impl App {
    /// The window the job's question window `id`, about to show, is owned by and locks; booked.
    pub(super) fn own_job_question(&mut self, id: window::Id) -> Option<window::Id> {
        let books = &mut self.dialog_windows;
        let owner = books.under_job_question(None).or(books.main());
        books.job_question_owner = owner.map(|owner| (id, owner));
        owner
    }

    /// A modal dialog's window shown after the job's question was, its progress window as a rule,
    /// lies in front of it with the keyboard: the question is owned by that window now and comes
    /// back to the front. Nothing while either is still on its way to the screen; the update that
    /// books it as shown asks again.
    pub(super) fn job_question_in_front(&mut self) -> Task<Message> {
        let books = &self.dialog_windows;
        let Some((id, owner)) = books.job_question_owner else {
            return Task::none();
        };
        let next = books.under_job_question(None).or(books.main());
        match next {
            Some(next) if next != owner && books.is_shown(id) && books.is_shown(next) => {
                self.hand_job_question(id, owner, next)
            }
            _ => Task::none(),
        }
    }

    /// Window `id` is about to close: the job's question it owns goes to the next window first.
    /// `None` when it owns none.
    pub(super) fn job_question_leaves(&mut self, id: window::Id) -> Option<Task<Message>> {
        let books = &self.dialog_windows;
        let (question, owner) = books.job_question_owner.filter(|(_, owner)| *owner == id)?;
        let next = books.under_job_question(Some(id)).or(books.main())?;
        Some(self.hand_job_question(question, owner, next))
    }

    /// Gives the question's window from `owner` to `next`, in front of it. The window on top keeps
    /// the keyboard: an MCP call's question over it stays there.
    fn hand_job_question(
        &mut self,
        question: window::Id,
        owner: window::Id,
        next: window::Id,
    ) -> Task<Message> {
        self.dialog_windows.job_question_owner = Some((question, next));
        let top = self
            .dialog_windows
            .top()
            .filter(|top| *top != question)
            .map_or_else(Task::none, window::gain_focus);
        self.job_question_released(question, owner)
            .chain(platform::dialog_window::show(question, Some(next), true))
            .chain(top)
    }

    /// The job's question window `id` closes or hides: its owner takes input again first, and a
    /// hidden one is the main window's, not a progress window's that goes with its job.
    pub(super) fn job_question_closes(&mut self, id: window::Id) -> Task<Message> {
        let owner = self
            .dialog_windows
            .job_question_owner
            .take_if(|(question, _)| *question == id);
        match owner {
            Some((_, owner)) => self.job_question_released(id, owner),
            None => Task::none(),
        }
    }

    /// The question's window `id` lets go of `owner`; the main window's lock stays, it is the
    /// modal windows' together (`DialogWindows::modal_open`).
    fn job_question_released(&self, id: window::Id, owner: window::Id) -> Task<Message> {
        if Some(owner) == self.dialog_windows.main() {
            Task::none()
        } else {
            platform::dialog_window::to_main(id)
        }
    }

    /// A file operation's question (a conflict, an error) in a window of its own comes to the
    /// front with each new question while its window is shown (one opening shows in front), its
    /// owner and the main window out of the taskbar first, and its taskbar button flashes until
    /// the person looks. As a card it draws in the main window: when one appears while a modeless
    /// dialog's window has the keyboard - the queue's, a Lister's, find files' -, the main window
    /// comes to the front and takes the keyboard, so the question is seen and its keys reach it. A
    /// window the main window owns stays in front of it.
    pub(super) fn question_to_front(&mut self) -> Task<Message> {
        let Some(id) = self.front_for_question() else {
            return Task::none();
        };
        let owner = self
            .dialog_windows
            .job_question_owner
            .filter(|(question, _)| *question == id)
            .map(|(_, owner)| owner);
        // Each new question in the window opens with the ring on its safe answer (RC-120-85).
        let focus = match self.question_window() {
            Some(kind) => self.opening_focus(kind),
            None => Task::none(),
        };
        self.restored(owner)
            .chain(window::gain_focus(id))
            .chain(focus)
            .chain(attention(id))
    }

    /// The window a new question of the file operations wants in front: its own, or the main
    /// window.
    pub(super) fn front_for_question(&mut self) -> Option<window::Id> {
        let asking = self.file_ops.jobs.asking().map(|job| job.id());
        match self.question_window() {
            Some(kind) => {
                let new = self.dialog_windows.new_question(asking);
                self.dialog_windows.visible(kind).filter(|_| new)
            }
            None => self.dialog_windows.question(asking),
        }
    }

    /// The main window and the window `owner` out of the taskbar: an owned window shows only with
    /// its owner.
    pub(super) fn restored(&self, owner: Option<window::Id>) -> Task<Message> {
        let main = self.dialog_windows.main();
        main.into_iter()
            .chain(owner.filter(|owner| Some(*owner) != main))
            .fold(Task::none(), |task, id| {
                task.chain(window::minimize(id, false))
            })
    }
}

/// The taskbar button of window `id` flashes until the person looks; nothing while it has the
/// keyboard.
pub(super) fn attention(id: window::Id) -> Task<Message> {
    window::request_user_attention(id, Some(window::UserAttention::Critical))
}

#[cfg(test)]
#[path = "job_question_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "job_question_keys_tests.rs"]
mod keys_tests;
