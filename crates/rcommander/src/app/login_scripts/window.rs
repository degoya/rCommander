//! The editor in the window: opened from the connection manager ("Login scripts..."), drawn as
//! a layer over it, or in a modeless window of its own beside it (RC-080-15); Escape, Close or
//! the window's X closes it, and asks first when something is not saved
//! (`unsaved.rs`). Its one button row: Delete at the left, Save (the default) and Close at the
//! right (RC-050-13). Its [`Action`]s run off the window's thread and come back as its own
//! messages; a script an agent changes meanwhile is read again with the list.

use iced::{
    Element, Length, Task,
    widget::{Id, column, container, operation, text},
};
use rc_engine::{
    Command, Engine, Outcome, login_script,
    settings::{WARN_SECRET_PROMPT_KEY, stored_bool},
};

use super::{
    Action, Editor, Message as EditorMsg,
    vault::{self, MASTER_FIELD, VaultMsg},
};
use crate::{
    app::{
        App, Effect, Message,
        escape::{enter, escape},
        field_walk,
        unsaved::{self, intercept as question_keys},
    },
    i18n::t,
    theme::{self, Tokens, icon::Icon, layout},
};

impl App {
    /// Opens the editor (once) and reads the scripts into it.
    pub(in crate::app) fn open_login_scripts(&mut self) -> Vec<Effect> {
        if self.login_scripts.is_some() {
            return Vec::new();
        }
        let (editor, action) = Editor::open();
        self.login_scripts = Some(editor);
        let mut effects = self.login_script_action(action);
        effects.push(Effect::Task(self.login_scripts_warn_task()));
        effects
    }

    /// Reads `login_scripts.warn_secret_prompt` into the open editor: when it opens and when the
    /// setting changes (RC-050-13).
    pub(in crate::app) fn login_scripts_warn_task(&self) -> Task<Message> {
        let (true, Some(db)) = (self.login_scripts.is_some(), self.db.clone()) else {
            return Task::none();
        };
        Task::perform(
            async move { stored_bool(&db, WARN_SECRET_PROMPT_KEY).await },
            |on| Message::LoginScripts(EditorMsg::WarnPrompt(on)),
        )
    }

    /// A message of the editor.
    pub(in crate::app) fn on_login_scripts(&mut self, message: EditorMsg) -> Vec<Effect> {
        if let EditorMsg::Unsaved(answer) = message {
            return self.unsaved_answer::<Editor>(answer);
        }
        // What would drop changes asks first; while it is asked only the engine's answers are
        // taken.
        let message = if answered(&message) {
            message
        } else {
            match self.unsaved_gate::<Editor>(message) {
                Ok(message) => message,
                Err(asked) => return asked,
            }
        };
        if matches!(message, EditorMsg::Close) {
            self.login_scripts = None;
            return Vec::new();
        }
        let Some(editor) = self.login_scripts.as_mut() else {
            return Vec::new();
        };
        let (asked, saving) = (editor.vault.is_some(), editor.stored.saving());
        let stored = matches!(message, EditorMsg::Saved(_, Ok(_)));
        let action = editor.apply(message);
        let asks = !asked && editor.vault.is_some();
        let saved = saving && !editor.stored.saving();
        let mut effects = self.login_script_action(action);
        if asks {
            effects.push(Effect::Task(operation::focus(Id::new(MASTER_FIELD))));
        }
        if saved && let Some(next) = self.unsaved_saved::<Editor>(stored) {
            effects.extend(next);
        }
        effects
    }

    /// The save the question before changes are dropped asks for.
    pub(super) fn save_login_script(&mut self) -> Vec<Effect> {
        let Some(editor) = self.login_scripts.as_mut() else {
            return Vec::new();
        };
        let action = editor.save();
        self.login_script_action(action)
    }

    /// A login script changed in the engine: the open editor's list is read again.
    pub(in crate::app) fn login_scripts_changed(&self) -> Vec<Effect> {
        if self.login_scripts.is_none() {
            return Vec::new();
        }
        self.login_script_action(Action::Dispatch(Command::ListLoginScripts))
    }

    /// While the editor is open the keys are its fields' (Escape closes it) and a click is its.
    pub(in crate::app) fn login_scripts_intercept(
        &mut self,
        message: &Message,
    ) -> Option<Vec<Effect>> {
        if self.login_scripts.as_ref()?.unsaved.is_some() {
            return question_keys(message, |answer| self.unsaved_answer::<Editor>(answer));
        }
        let editor = self.login_scripts.as_ref()?;
        match message {
            // The question before a deletion and the master password's prompt take their keys
            // first; one a button or a field of them took comes captured and is no answer.
            Message::Key(chord) | Message::KeyCaptured(chord)
                if editor.answer(chord).is_some()
                    && (matches!(message, Message::Key(_)) || *chord == escape()) =>
            {
                let answer = editor.answer(chord)?;
                Some(self.on_login_scripts(answer))
            }
            Message::Key(chord) | Message::KeyCaptured(chord) if *chord == escape() => {
                Some(self.on_login_scripts(EditorMsg::Close))
            }
            // Tab a field did not take walks the focus ring; Enter no field or button took is
            // Save, the default button (RC-080-16).
            Message::Key(chord) if field_walk::tab(chord).is_some() => field_walk::walk_key(chord),
            Message::Key(chord) if *chord == enter() => {
                Some(self.on_login_scripts(EditorMsg::Save))
            }
            Message::Key(_) | Message::KeyCaptured(_) | Message::Press => Some(Vec::new()),
            Message::CloseLoginScripts => Some(self.on_login_scripts(EditorMsg::Close)),
            _ => None,
        }
    }

    /// The editor's layer of the window's dialog stack, while it is open.
    pub(in crate::app) fn login_scripts_layer(
        &self,
        tokens: &'static Tokens,
    ) -> Option<Element<'_, Message>> {
        let body = self.login_scripts_body()?;
        // A large dialog: the head, the editor in the room left, Close at the bottom right.
        let title = text(t!("login_scripts.title"))
            .size(18)
            .font(theme::UI_FONT);
        Some(theme::large_dialog(
            Message::dialog_head(title),
            body,
            tokens,
        ))
    }

    /// The editor and its Close, while it is open: in the large dialog, or filling a window of
    /// its own (RC-080-15, `dialog_windows.rs`).
    pub(in crate::app) fn login_scripts_body(&self) -> Option<Element<'_, Message>> {
        let editor = self.login_scripts.as_ref()?;
        let tokens = theme::tokens(self.dark);
        let deletable = editor.draft.id.is_some();
        let question = editor.question();
        let form = container(editor.view(tokens).map(Message::LoginScripts)).height(Length::Fill);
        // Save is the default (Enter); Delete, which acts on the open script, stands apart at the
        // left (RC-050-13).
        let buttons = match &editor.unsaved {
            // The question before changes are dropped takes the buttons' place (RC-130-52).
            Some(question) => unsaved::view(
                question,
                |answer| Message::LoginScripts(EditorMsg::Unsaved(answer)),
                tokens,
            ),
            None => layout::button_row(
                Some(layout::primary_icon_button(
                    Icon::Save,
                    t!("login_scripts.save"),
                    Some(Message::LoginScripts(EditorMsg::Save)),
                )),
                [layout::secondary_icon_button(
                    Icon::Close,
                    t!("connections.close"),
                    Some(Message::CloseLoginScripts),
                )],
                [layout::secondary_icon_button(
                    Icon::Delete,
                    t!("login_scripts.delete"),
                    deletable.then_some(Message::LoginScripts(EditorMsg::Delete)),
                )],
            ),
        };
        let mut body = column![form].spacing(12);
        if let Some(question) = question {
            body = body.push(layout::delete_question(
                question,
                |yes| Message::LoginScripts(EditorMsg::Confirm(yes)),
                tokens,
            ));
        }
        Some(body.push(buttons).into())
    }

    fn login_script_action(&self, action: Action) -> Vec<Effect> {
        let task = match action {
            Action::None => return Vec::new(),
            Action::Save(number, command) => {
                let engine = self.engine.clone();
                Task::perform(save(engine, number, command), Message::LoginScripts)
            }
            Action::Dispatch(command) => Task::future(dispatch(self.engine.clone(), command))
                .and_then(|message| Task::done(Message::LoginScripts(message))),
            Action::Rehearse(script, sample) => Task::perform(
                async move {
                    login_script::rehearse(&script, &sample)
                        .await
                        .map_err(|error| error.code())
                },
                |result| Message::LoginScripts(EditorMsg::Rehearsed(result)),
            ),
        };
        vec![Effect::Task(task)]
    }
}

/// Whether `message` is an answer to the editor, not something done in it.
fn answered(message: &EditorMsg) -> bool {
    matches!(
        message,
        EditorMsg::Listed(_)
            | EditorMsg::Saved(..)
            | EditorMsg::SecretStored(_)
            | EditorMsg::SecretRemoved(_)
            | EditorMsg::Deleted(..)
            | EditorMsg::Rehearsed(_)
            | EditorMsg::WarnPrompt(_)
            | EditorMsg::Vault(VaultMsg::Opened(_))
    )
}

/// Runs the save `number`, a `login_scripts.create` or `.update`.
async fn save(engine: Engine, number: u64, command: Command) -> EditorMsg {
    let answer = match engine.dispatch(command).await {
        Ok(Outcome::LoginScript { script }) => Ok(script),
        Ok(_) => Err("database_error"),
        Err(error) => Err(error.code()),
    };
    EditorMsg::Saved(number, answer)
}

/// Runs an editor's command; its outcome as the editor's message. Every command of the editor
/// answers a list, a script or a deletion; another answer leaves the editor as it is.
async fn dispatch(engine: Engine, command: Command) -> Option<EditorMsg> {
    let listing = matches!(command, Command::ListLoginScripts);
    let deleting = match &command {
        Command::DeleteLoginScript { id } => Some(*id),
        _ => None,
    };
    let storing = matches!(command, Command::SetLoginScriptSecret { .. });
    let clearing = matches!(command, Command::ClearLoginScriptSecret { .. });
    let opening = vault::opens(&command);
    Some(match engine.dispatch(command).await {
        Ok(Outcome::LoginScripts { scripts }) => EditorMsg::Listed(Ok(scripts)),
        Ok(Outcome::LoginScript { script }) if storing => EditorMsg::SecretStored(Ok(script)),
        Ok(Outcome::LoginScript { script }) if clearing => EditorMsg::SecretRemoved(Ok(script)),
        Ok(Outcome::Vault(_)) if opening => EditorMsg::Vault(VaultMsg::Opened(Ok(()))),
        Ok(Outcome::LoginScriptDeleted { .. }) => EditorMsg::Deleted(deleting?, Ok(())),
        Ok(_) => return None,
        Err(error) if listing => EditorMsg::Listed(Err(error.code())),
        Err(error) if deleting.is_some() => EditorMsg::Deleted(deleting?, Err(error.code())),
        Err(error) if storing => EditorMsg::SecretStored(Err(error.code())),
        Err(error) if clearing => EditorMsg::SecretRemoved(Err(error.code())),
        Err(error) if opening => EditorMsg::Vault(VaultMsg::Opened(Err(error.code()))),
        Err(error) => {
            tracing::warn!(
                code = error.code(),
                "a command of the login-script editor failed"
            );
            return None;
        }
    })
}

#[cfg(test)]
#[path = "window_tests.rs"]
mod tests;
