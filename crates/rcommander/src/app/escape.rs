//! Escape cancels every dialog, always (owner, 2026-10-18; RC-080-15) - the one place for it.
//!
//! A dialog's close X ([`Message::close_dialog`]) and the title bar's X of a dialog in a window
//! of its own send Escape; each dialog takes Escape as its Cancel or Close. A text field that has
//! the keyboard uses Escape itself (iced's `text_input` lets go of the keys and captures it), so
//! the key would reach the dialog as [`Message::KeyCaptured`], which many dialogs ignore: while a
//! dialog is open, a captured Escape counts as a plain one ([`App::escape_to_dialog`]). Without a
//! dialog it stays captured - a terminal's Escape is the shell's, the command line's clears it.
//!
//! What Escape does where a dialog has more than one layer is the dialog's own, and written in
//! `docs/design.md` ("Keyboard first"): a question inside a dialog (a delete confirmation, the
//! master-password prompt, a name typed into the tree, the synchronize confirmation) goes first;
//! a running search or comparison stops first; a progress window goes to the background; a job's
//! conflict or error question is cancelled; an MCP question is denied.

use rc_engine::Chord;

use super::{App, Message, dialog_windows::DialogWindow};

/// The Escape key without modifiers.
pub fn escape() -> Chord {
    Chord::plain("Escape").expect("Escape is a named key")
}

/// The Enter key without modifiers: a dialog's default button (RC-080-16).
pub fn enter() -> Chord {
    Chord::plain("Enter").expect("Enter is a named key")
}

impl App {
    /// `message` as the window takes it: nothing of a key that closed a menu a moment ago - a
    /// menu takes its keys itself (`popup/menu.rs`), and its Escape is not the dialog's below it
    /// -, F10 as `keys.f10` says (RC-080-17: it closes a dialog as Escape does, or quits), and a
    /// captured Escape for an open dialog.
    pub(super) fn closing_key(&mut self, message: Message) -> Option<Message> {
        if matches!(
            message,
            Message::Key(_) | Message::KeyCaptured(_) | Message::Press
        ) {
            let shut = std::mem::take(&mut self.menu_shut);
            if (shut || self.menu_has_keys()) && matches!(message, Message::KeyCaptured(_)) {
                return None;
            }
        }
        self.f10_key(message)
            .map(|message| self.escape_to_dialog(message))
    }

    /// Whether a menu with submenus is open over the main window: a key it took - the Escape that
    /// closes a submenu alone too - is nobody else's.
    fn menu_has_keys(&self) -> bool {
        self.button_bar.context.is_some()
            || self.button_bar.menu.is_some()
            || self.tabs.popup.is_some()
            || self.drive_bar.menu.is_some()
            || self.dialog_windows.menu_bar.open.is_open()
    }

    /// `message`, with a captured Escape turned into a plain one while a dialog is open.
    pub(super) fn escape_to_dialog(&self, message: Message) -> Message {
        match message {
            Message::KeyCaptured(chord) if chord == escape() && self.dialog_open() => {
                Message::Key(chord)
            }
            message => message,
        }
    }

    /// Whether a dialog, a question, a menu or a popup is open - something Escape closes. A
    /// large dialog in a modeless window of its own counts while that window has the keyboard
    /// (`dialog_windows/own.rs`).
    pub(super) fn dialog_open(&self) -> bool {
        let manager = self.has_keys(DialogWindow::Connections);
        let panels = self.settings.is_some()
            || self.database.is_some()
            || self.properties.is_some()
            || self.quick.is_some()
            || self.archive.is_some()
            || self.checksum_has_keys()
            || (manager && self.connections.is_some())
            || (self.workspaces.is_some() && self.has_keys(DialogWindow::Workspaces))
            || (self.user_commands.window.is_some() && self.has_keys(DialogWindow::Commands))
            || (self.button_bar.window.is_some() && self.has_keys(DialogWindow::ButtonBar))
            || self.user_commands.ask.is_some()
            || self.vault_password.is_some()
            || (self.associations.is_some() && self.has_keys(DialogWindow::Associations))
            || self.ssh_exec_has_keys()
            || self.login_scripts_have_keys()
            || self.multi_rename.is_some()
            || self.tree.dialog.is_some()
            || self.tools.select_open()
            || self.tools.filter.is_some()
            || (self.tools.usage.is_some() && self.has_keys(DialogWindow::DiskUsage))
            || (self.tools.scan.results.is_some() && self.has_keys(DialogWindow::Scan))
            || self.tools.scan.start.is_some()
            || self.palette.is_some()
            || self.queue_has_keys()
            || self.context_menu.is_some()
            || self.dialog_windows.menu_bar.open.is_open()
            || (self.search.as_ref().is_some_and(|dialog| dialog.open)
                && self.has_keys(DialogWindow::Search));
        let questions = self.vault_offer
            || self.quit.asking.is_some()
            || self.quit.remote.asks()
            || self.quit.remote.list.is_some()
            || !self.mcp_questions.is_empty()
            || self.host_keys.shown().is_some()
            || self.cert_trust.shown().is_some()
            || self.plugin_ask.asks()
            || self.file_ops.modal()
            || self.drag.asking()
            || self.terms.paste.is_some()
            || self.terms.picker.is_some()
            // A question in a window of its own, the synchronization's confirmation too.
            || self.question_with_keys().is_some();
        let compare = self.compare.diff.is_some() || self.compare.sync.is_some();
        let overlays = (compare && self.has_keys(DialogWindow::Compare))
            || self.lister_has_keys()
            || self.tabs_have_keys()
            || self.drive_bar.menu.is_some()
            || self.drive_bar.context.is_some()
            || self.drive_bar.dialog.is_some();
        panels || questions || overlays
    }
}

#[cfg(test)]
#[path = "escape_tests.rs"]
mod tests;
