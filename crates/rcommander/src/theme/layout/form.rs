//! The building blocks the editor windows and the forms share (RC-120-31): the frame of a window
//! with a list on the left and the form of its row at the cursor on the right - the associations',
//! the own commands', the workspaces' and the button bars' -, its note in the one row of buttons,
//! a line of a form with its label in a column of its own, a line in from the labels, a choice
//! among labelled values and the small button of a list.

use std::fmt;

use iced::{
    Alignment, Element, Length,
    widget::{Column, Row, Space, button, column, container, pick_list, row, text},
};

use super::{keyed, marked_icon_button, secondary_button};
use crate::{
    i18n::{error_text, t},
    theme::{self, TEXT_SIZE, Tokens, fit, focus, icon::Icon, settle},
};

/// The space between the list and the form of an editor window.
const SPLIT_SPACING: f32 = 16.0;
/// The space between the rows of an editor window and between the buttons of its last row.
const EDITOR_SPACING: f32 = 12.0;
/// The space between a form's label column and its controls.
const LABEL_SPACING: f32 = 8.0;

/// The list on the left and the form on the right, sharing the width 2:3, both as high as the
/// window lets them be.
pub fn list_and_form<'a, Message: 'a>(
    list: impl Into<Element<'a, Message>>,
    form: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    row![
        container(list)
            .width(Length::FillPortion(2))
            .height(Length::Fill),
        container(form)
            .width(Length::FillPortion(3))
            .height(Length::Fill),
    ]
    .spacing(SPLIT_SPACING)
    .height(Length::Fill)
    .into()
}

/// The note of an editor window: `(text, error)` - an error in the danger colour, anything else
/// in the secondary one -, wrapping, never cut; an empty space without one.
fn editor_note<'a, Message: 'a>(
    note: Option<&'a (String, bool)>,
    tokens: &Tokens,
) -> Element<'a, Message> {
    match note {
        Some((note, error)) => {
            let color = if *error {
                tokens.status.danger
            } else {
                tokens.text_secondary
            };
            fit::label(note.as_str())
                .color(color)
                .wrapping(text::Wrapping::WordOrGlyph)
                .into()
        }
        None => Space::new().into(),
    }
}

/// An editor window's one row of buttons: `before` if any, then the note taking the width there
/// is ([`editor_note`]), then `after`.
pub fn editor_buttons<'a, Message: 'a>(
    before: Option<Element<'a, Message>>,
    note: Option<&'a (String, bool)>,
    after: impl IntoIterator<Item = Element<'a, Message>>,
    tokens: &Tokens,
) -> Element<'a, Message> {
    Row::new()
        .extend(before)
        .push(container(editor_note(note, tokens)).width(Length::Fill))
        .extend(after)
        .spacing(EDITOR_SPACING)
        .align_y(Alignment::Center)
        .into()
}

/// The answer to an editor window's command: a refusal - the error code - in its `note`, `None`
/// then; else the note cleared and the outcome.
pub fn editor_answer<T>(
    note: &mut Option<(String, bool)>,
    answer: Result<T, &'static str>,
) -> Option<T> {
    match answer {
        Ok(outcome) => {
            *note = None;
            Some(outcome)
        }
        Err(code) => {
            *note = Some((error_text(code), true));
            None
        }
    }
}

/// An editor window's whole: `head` - the tabs, the row of the bar to edit - if any, the page
/// (`main`, mostly [`list_and_form`]) and the one row of buttons ([`editor_buttons`]).
pub fn editor_frame<'a, Message: 'a>(
    head: Option<Element<'a, Message>>,
    main: impl Into<Element<'a, Message>>,
    buttons: Element<'a, Message>,
) -> Element<'a, Message> {
    Column::with_children(head)
        .push(main)
        .push(buttons)
        .spacing(EDITOR_SPACING)
        .into()
}

/// A line of a form: `label` in the labels' column, `width` wide, and `control` beside it.
pub fn label_row<'a, Message: 'a>(
    width: f32,
    label: impl Into<Element<'a, Message>>,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    row![container(label).width(width), control.into()]
        .spacing(LABEL_SPACING)
        .align_y(Alignment::Center)
        .into()
}

/// `control` under the controls of a form whose labels are `width` wide, in from them: a
/// checkbox that carries its own label, a line of help, an error.
pub fn indented<'a, Message: 'a>(
    width: f32,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    row![Space::new().width(width), control.into()]
        .spacing(LABEL_SPACING)
        .into()
}

/// A value and its text in a list.
#[derive(Debug, Clone, PartialEq)]
pub struct Labeled<T>(pub T, pub String);

impl<T> fmt::Display for Labeled<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.1)
    }
}

/// A choice among `options`, `current` chosen if it is one of them, `width` wide: a stop of the
/// ring named `label` - the arrows choose the option before and after, as a closed combo box
/// does. A stop still, to be given an id.
pub fn choice<'a, T, Message>(
    options: Vec<Labeled<T>>,
    current: Option<&T>,
    on_select: impl Fn(T) -> Message + 'a,
    label: &str,
    width: impl Into<Length>,
) -> focus::Stop<'a, Message>
where
    T: Clone + PartialEq + 'a,
    Message: Clone + 'a,
{
    let selected = current
        .and_then(|current| options.iter().find(|option| option.0 == *current))
        .cloned();
    let pick = move |picked: Labeled<T>| on_select(picked.0);
    let moves = focus::moves(&options, selected.as_ref(), &pick);
    let list = pick_list(options, selected, pick)
        .text_size(TEXT_SIZE)
        .width(width);
    focus::Stop::pick(list, label, moves)
}

/// A question about a deletion inside an editor window: `question`, Delete and Keep, which send
/// `answer` with `true` and `false`.
pub fn delete_question<'a, Message: Clone + 'a>(
    question: String,
    answer: impl Fn(bool) -> Message,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let name = question.clone();
    let asked = container(
        column![
            fit::prose(question),
            row![
                Space::new().width(Length::Fill),
                secondary_button(t!("connections.yes"), Some(answer(true))),
                secondary_button(t!("connections.no"), Some(answer(false))),
            ]
            .spacing(LABEL_SPACING),
        ]
        .spacing(LABEL_SPACING),
    )
    .padding(LABEL_SPACING)
    .style(move |_| theme::panel(tokens, true));
    settle::question(name, asked)
}

/// A small button of a list with its icon - or its title alone -, a stop of the focus ring with
/// the access key its title marks; its title stays on one line, a row of them wraps instead.
/// `None` draws it disabled.
pub fn small_icon_button<'a, Message: Clone + 'a>(
    icon: Option<Icon>,
    title: &'a str,
    message: Option<Message>,
) -> Element<'a, Message> {
    let face = button(marked_icon_button(icon, title))
        .padding([4, 10])
        .style(button::secondary)
        .on_press_maybe(message.clone());
    keyed(focus::Stop::button(face, title, message), title)
}

#[cfg(test)]
#[path = "form_tests.rs"]
mod tests;
