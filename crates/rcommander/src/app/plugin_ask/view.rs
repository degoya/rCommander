//! Drawing a plugin's question: a small card over the window or a window of its own
//! (`dialog_windows/questions.rs`). The plugin's words stay in a frame that scrolls; the title,
//! the line about who asks and the buttons are ours, in the interface's language.

use std::borrow::Cow;

use iced::{
    Background, Border, Element, Length,
    widget::{Column, button, column, container, radio, scrollable, text, text_input},
};
use rc_engine::plugins::{PluginQuestion, PluginQuestionKind};

use super::{Button, PluginAskMsg, Top};
use crate::{
    app::{App, Message},
    i18n::t,
    theme::{self, Tokens, fit, focus, icon::Icon, layout, settle},
};

/// The control the keyboard starts on: No, the options, or the text field.
pub const FIRST_ID: &str = "rcommander.plugin_ask.first";
/// The scrolling list of options.
pub(super) const OPTIONS_ID: &str = "rcommander.plugin_ask.options";

/// The most room the question's text and the options take; the rest scrolls.
const TEXT_HEIGHT: f32 = 96.0;
const OPTIONS_HEIGHT: f32 = 160.0;

fn wrap(message: PluginAskMsg) -> Message {
    Message::PluginAsk(message)
}

impl App {
    /// The question on top over the window; `None` while no plugin asks.
    pub(in crate::app) fn plugin_ask_layer(
        &self,
        tokens: &'static Tokens,
    ) -> Option<Element<'_, Message>> {
        let title = fit::label_or_glyph(self.plugin_ask_title()?).font(theme::UI_FONT_STRONG);
        Some(layout::dialog_card(
            Message::dialog_head(title),
            self.plugin_ask_body(tokens)?,
            layout::SMALL_DIALOG_WIDTH,
            tokens,
        ))
    }

    /// Which plugin asks: in the card's head, or in the window's title bar.
    pub(in crate::app) fn plugin_ask_title(&self) -> Option<String> {
        let (question, _) = self.plugin_ask.shown()?;
        Some(t!("plugin_ask.title", plugin = one_line(&question.name)))
    }

    /// The question, what it asks for and its buttons: on its card, or filling a window of its
    /// own.
    pub(in crate::app) fn plugin_ask_body(
        &self,
        tokens: &'static Tokens,
    ) -> Option<Element<'_, Message>> {
        let (question, top) = self.plugin_ask.shown()?;
        let asked = match &question.text {
            Some(text) => one_line(text),
            None => Cow::Borrowed(t!("plugin_ask.no_text")),
        };
        let note = match question.kind {
            PluginQuestionKind::Text { .. } => t!("plugin_ask.note_text"),
            PluginQuestionKind::Confirm | PluginQuestionKind::Choice { .. } => {
                t!("plugin_ask.note")
            }
        };
        let body = Column::new()
            .spacing(10)
            .push(framed(fit::prose(asked), tokens))
            .extend(answer(question, top))
            .push(fit::help_line(note, tokens))
            .push(buttons(question, top));
        Some(settle::question(("plugin", question.id), body))
    }
}

/// `text` with nothing unseen in it: the engine cleaned it, and it is looked at again here.
fn one_line(text: &str) -> Cow<'_, str> {
    theme::ellipsis::visible(text)
}

/// The plugin's words in a frame of their own.
fn framed<'a>(words: text::Text<'a>, tokens: &'static Tokens) -> Element<'a, Message> {
    let words = scrollable(container(words).padding([8, 10])).width(Length::Fill);
    container(words)
        .max_height(TEXT_HEIGHT)
        .style(move |_| container::Style {
            background: Some(Background::Color(tokens.header)),
            border: Border::default()
                .rounded(4.0)
                .width(1.0)
                .color(tokens.stroke),
            ..container::Style::default()
        })
        .into()
}

/// What stands between the question and its buttons: the options or the text field.
fn answer<'a>(question: &'a PluginQuestion, top: &'a Top) -> Option<Element<'a, Message>> {
    match &question.kind {
        PluginQuestionKind::Confirm => None,
        PluginQuestionKind::Choice { options } => Some(choices(question.id, options, top.choice)),
        PluginQuestionKind::Text { .. } => Some(field(question.id, &top.text)),
    }
}

/// The options as one stop of the ring, whose arrows choose; they wrap rather than run out of the
/// dialog, and more than fit scroll.
fn choices(id: u64, options: &[Option<String>], chosen: Option<u32>) -> Element<'_, Message> {
    let choose = move |index: u32| wrap(PluginAskMsg::Choose(id, index));
    let indexes: Vec<u32> = (0..).take(options.len()).collect();
    let moves = focus::moves(&indexes, chosen.as_ref(), &choose);
    let rows = indexes.iter().zip(options).map(|(index, option)| {
        radio(
            option_label(*index, option.as_deref()),
            *index,
            chosen,
            choose,
        )
        .size(14)
        .text_size(theme::TEXT_SIZE)
        .font(theme::UI_FONT)
        .text_wrapping(text::Wrapping::WordOrGlyph)
        .width(Length::Fill)
        .into()
    });
    let list = scrollable(Column::with_children(rows).spacing(6).padding([2, 12]))
        .id(OPTIONS_ID)
        .width(Length::Fill);
    let list = container(list).max_height(OPTIONS_HEIGHT);
    focus::Stop::pick(list, t!("plugin_ask.options"), moves)
        .id(FIRST_ID)
        .into()
}

/// An option in the plugin's words, or by its number where the plugin has no text for it.
pub(super) fn option_label(index: u32, option: Option<&str>) -> String {
    match option {
        Some(option) => one_line(option).into_owned(),
        None => t!("plugin_ask.option", number = index + 1),
    }
}

/// The text field under its label: an open field, never a password's.
fn field(id: u64, typed: &str) -> Element<'_, Message> {
    let field = text_input("", typed)
        .id(FIRST_ID)
        .font(theme::UI_FONT)
        .size(theme::TEXT_SIZE)
        .padding([5, 8])
        .style(theme::text_field)
        .on_input(move |typed| wrap(PluginAskMsg::Input(id, typed)))
        .on_submit(wrap(PluginAskMsg::Key(id, Button::Ok)));
    column![fit::label(t!("plugin_ask.answer")), field]
        .spacing(4)
        .into()
}

/// Yes and No, No with the ring; or OK, once there is something to say, and Cancel.
fn buttons<'a>(question: &PluginQuestion, top: &Top) -> Element<'a, Message> {
    let id = question.id;
    let (primary, secondary) = match question.kind {
        PluginQuestionKind::Confirm => (
            press(id, Button::Yes, Icon::Confirm, t!("plugin_ask.yes"), true).into(),
            press(id, Button::No, Icon::Close, t!("plugin_ask.no"), true).id(FIRST_ID),
        ),
        PluginQuestionKind::Choice { .. } | PluginQuestionKind::Text { .. } => {
            let ready =
                top.choice.is_some() || matches!(question.kind, PluginQuestionKind::Text { .. });
            (
                press(id, Button::Ok, Icon::Confirm, t!("plugin_ask.ok"), ready).into(),
                press(
                    id,
                    Button::Cancel,
                    Icon::Close,
                    t!("plugin_ask.cancel"),
                    true,
                ),
            )
        }
    };
    layout::deliberate_button_row(Some(primary), [secondary.into()], [])
}

/// A button of the question `id`: a click answers once the question has stood a
/// moment (`theme::settle`), Enter and Space on its stop only once
/// the question's keys work ([`PluginAskMsg::Key`]). Without an access key, so no letter typed as
/// the question appears answers it.
fn press<'a>(
    id: u64,
    which: Button,
    icon: Icon,
    label: &'static str,
    ready: bool,
) -> focus::Stop<'a, Message> {
    let style = match which {
        Button::Yes | Button::Ok => button::primary,
        Button::No | Button::Cancel => button::secondary,
    };
    let click = ready.then(|| wrap(PluginAskMsg::Press(id, which)));
    let key = ready.then(|| wrap(PluginAskMsg::Key(id, which)));
    let face = button(layout::icon_button(icon, label))
        .padding(layout::BUTTON_PADDING)
        .style(style)
        .on_press_maybe(click);
    focus::Stop::button(face, label, key)
}
