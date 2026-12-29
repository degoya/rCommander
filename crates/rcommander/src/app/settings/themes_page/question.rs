//! The questions of the Themes tab before something is lost (RC-130-55): an own theme deleted, and
//! an export over a file that is there. Each stands under the buttons that asked, says what
//! follows and is answered by its two buttons, Enter and Escape, as the Plugins page's questions
//! are; no access keys, as there.
//!
//! The answer is for what was asked: the theme by its id, whichever is marked by then, and the
//! file with the bytes exported. A new listing closes the question about a theme that is gone,
//! renamed or in use meanwhile ([`relisted`]); every other button, page and tab closes either.

use iced::{
    Element, Length,
    widget::{Column, container},
};
use rc_engine::{Chord, settings::themes::ThemesState};

use super::{
    ThemesMsg, ThemesPage,
    file::Export,
    page_message,
    usage::{self, Environment},
    wsl,
};
use crate::{
    app::{
        Message,
        settings::{draft::Draft, view::label},
    },
    i18n::t,
    theme::{self, Tokens, fit, icon::Icon, layout, settle},
};

/// The id of the question's container, scrolled into view when it opens: the button may be a
/// row's context menu, far from it.
pub const QUESTION: &str = "settings.themes.question";

/// What waits for a yes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Question {
    /// The own theme `id`, shown as `name`, deleted.
    Delete { id: String, name: String },
    /// The export written over the file that is there.
    Overwrite(Export),
}

/// The answer to the open question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    Confirm,
    Cancel,
}

/// The question before the marked theme is deleted; `None` when none can be: built in, a mode
/// draws with it, or a command runs.
pub(super) fn deletion(page: &ThemesPage) -> Option<Question> {
    let theme = page.marked().filter(|theme| !theme.builtin)?;
    (!page.busy && !page.chosen(&theme.id)).then(|| Question::Delete {
        id: theme.id.clone(),
        name: theme.name.clone(),
    })
}

/// `reply` to the open question, which closes: what was asked and may be done now, `None` for a
/// Cancel, without a question and while a command runs.
pub(super) fn answered(page: &mut ThemesPage, reply: Reply) -> Option<Question> {
    if reply == Reply::Confirm && page.busy {
        return None;
    }
    page.question
        .take()
        .filter(|_| reply == Reply::Confirm)
        .inspect(|_| page.busy = true)
}

/// The themes were read again as `state`: a theme that is gone, has another name or draws a mode
/// now is no longer asked about.
pub(super) fn relisted(page: &mut ThemesPage, state: &ThemesState) {
    let stands = match &page.question {
        Some(Question::Delete { id, name }) => {
            state.theme(id).is_some_and(|theme| theme.name == *name) && !state.chosen.contains(id)
        }
        Some(Question::Overwrite(_)) | None => true,
    };
    if !stands {
        page.question = None;
    }
}

/// The question's keys: Enter confirms, Escape cancels; `None` for every other key.
pub(super) fn reply_of(chord: &Chord) -> Option<Reply> {
    match chord.key.as_str() {
        "Enter" if chord.is_plain() => Some(Reply::Confirm),
        "Escape" if chord.is_plain() => Some(Reply::Cancel),
        _ => None,
    }
}

/// Where the theme `id` is used as far as the tab knows: the modes and distributions the draft
/// gives it to, and how many connections; `None` when nowhere.
fn used(page: &ThemesPage, id: &str, draft: &Draft, state: &ThemesState) -> Option<String> {
    let theme = state.theme(id)?;
    let mut places: Vec<String> = usage::used_by(theme, draft, state, wsl::SHOWN)
        .iter()
        .map(Environment::tag)
        .collect();
    let connections = page.assigned.connections_with(id);
    if connections > 0 {
        places.push(t!(
            "settings.themes.delete_connections",
            count = connections
        ));
    }
    (!places.is_empty()).then(|| t!("settings.themes.delete_used", places = places.join(", ")))
}

/// The open question's card: what is asked, what follows, and the answer and Cancel.
pub(super) fn card<'a>(
    page: &'a ThemesPage,
    question: &'a Question,
    draft: &Draft,
    state: &ThemesState,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let mut lines = Column::new().spacing(4);
    let (warning, answer, icon) = match question {
        Question::Delete { id, name } => {
            lines = lines.push(label(t!("settings.themes.delete_question", name = name)));
            if let Some(used) = used(page, id, draft, state) {
                lines = lines.push(fit::prose(used));
            }
            (
                t!("settings.themes.delete_warning"),
                t!("settings.themes.delete_confirm"),
                Icon::Delete,
            )
        }
        Question::Overwrite(export) => {
            lines = lines
                .push(label(t!("settings.themes.export_question")))
                .push(fit::prose(export.path.to_string_lossy().into_owned()));
            (
                t!("settings.themes.export_warning"),
                t!("settings.themes.export_confirm"),
                Icon::Export,
            )
        }
    };
    let on = |reply: Reply| Some(page_message(ThemesMsg::Question(reply)));
    let buttons = layout::button_row(
        None,
        [
            layout::secondary_icon_button(icon, answer, on(Reply::Confirm)),
            layout::secondary_icon_button(
                Icon::Close,
                t!("settings.themes.question_cancel"),
                on(Reply::Cancel),
            ),
        ],
        [Element::from(
            fit::prose(warning).color(tokens.status.danger),
        )],
    );
    let asked = container(lines.push(buttons))
        .id(QUESTION)
        .padding(10)
        .style(move |_| theme::header(tokens))
        .width(Length::Fill);
    settle::question(format!("{question:?}"), asked)
}

#[cfg(test)]
#[path = "question_tests.rs"]
mod tests;
