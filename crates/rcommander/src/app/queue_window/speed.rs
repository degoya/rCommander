//! The speed limit in the queue window (RC-130-83): what holds now beside the running jobs' speed,
//! and a button that opens a field for another value. It is the setting `transfers.speed_limit_kib`
//! of the Transfers page, set by the registry's `settings.set`; the queue takes it at once.

use iced::{
    Alignment, Element, Length,
    widget::{Column, Id, Row, operation, row, text_input},
};
use rc_engine::{
    Command,
    settings::{SettingKind, TRANSFER_SPEED_LIMIT_KEY, setting},
};
use serde_json::Value;

use super::{QueueMsg, QueueWindow};
use crate::{
    app::{App, Effect, Message},
    format,
    i18n::t,
    theme::{
        self, Tokens,
        fit::{self, line},
        icon::Icon,
        layout::secondary_icon_button,
    },
};

/// The id of the field.
const FIELD_ID: &str = "rcommander.queue.speed_limit";

/// The open field.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LimitField {
    pub text: String,
    /// What it held was refused: the range shows.
    pub refused: bool,
}

#[derive(Debug, Clone)]
pub enum LimitMsg {
    /// The button: the field opens with the limit that holds.
    Open,
    Input(String),
    /// Enter in the field, or OK.
    Submit,
    Cancel,
}

fn msg(message: LimitMsg) -> Message {
    Message::Queue(QueueMsg::Limit(message))
}

/// `text` as a value the setting takes; an empty field is no limit.
fn value_of(text: &str) -> Option<Value> {
    let text = text.trim();
    let kib = if text.is_empty() {
        0
    } else {
        text.parse::<i64>().ok()?
    };
    setting(TRANSFER_SPEED_LIMIT_KEY)?
        .check(&Value::from(kib))
        .ok()
}

impl App {
    /// A message of the speed limit's button and field.
    pub(super) fn on_speed_limit(&mut self, message: LimitMsg) -> Vec<Effect> {
        let active = self.active;
        let Some(window) = self.queue_window.as_mut() else {
            return Vec::new();
        };
        match message {
            LimitMsg::Open => {
                // One field at a time has the keys.
                window.naming = None;
                window.limit_field = Some(LimitField {
                    text: window.limit_kib.to_string(),
                    refused: false,
                });
                vec![Effect::Task(iced::Task::batch([
                    operation::focus(Id::new(FIELD_ID)),
                    operation::select_all(Id::new(FIELD_ID)),
                ]))]
            }
            LimitMsg::Input(text) => {
                if let Some(field) = &mut window.limit_field {
                    field.text = text;
                    field.refused = false;
                }
                Vec::new()
            }
            LimitMsg::Submit => {
                let Some(field) = &mut window.limit_field else {
                    return Vec::new();
                };
                let Some(value) = value_of(&field.text) else {
                    field.refused = true;
                    return Vec::new();
                };
                window.limit_field = None;
                let set = Command::SetSetting {
                    key: TRANSFER_SPEED_LIMIT_KEY.to_owned(),
                    value,
                };
                vec![Effect::Dispatch(active, vec![set])]
            }
            LimitMsg::Cancel => {
                window.limit_field = None;
                Vec::new()
            }
        }
    }
}

/// The limit that holds, when there is one, and the button that opens the field.
pub(super) fn control<'a>(
    window: &'a QueueWindow,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let now = (window.limit_kib > 0).then(|| {
        let limit = format::count(window.limit_kib);
        line(t!("queue.speed_limit.now", limit = limit)).color(tokens.text_secondary)
    });
    let open = secondary_icon_button(
        Icon::Edit,
        t!("queue.speed_limit"),
        Some(msg(LimitMsg::Open)),
    );
    Row::new()
        .extend(now.map(Element::from))
        .push(open)
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
}

/// The field with OK and Cancel, and the range once a value was refused.
pub(super) fn field<'a>(field: &'a LimitField, tokens: &'static Tokens) -> Element<'a, Message> {
    let label = t!("queue.speed_limit.field");
    let entry = row![
        line(label),
        text_input("", &field.text)
            .id(FIELD_ID)
            .on_input(|text| msg(LimitMsg::Input(text)))
            .on_submit(msg(LimitMsg::Submit))
            .font(theme::UI_FONT)
            .size(theme::TEXT_SIZE)
            .padding([6, 8])
            .width(120),
        secondary_icon_button(
            Icon::Confirm,
            t!("queue.name.ok"),
            Some(msg(LimitMsg::Submit))
        ),
        secondary_icon_button(
            Icon::Close,
            t!("queue.name.cancel"),
            Some(msg(LimitMsg::Cancel))
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let max = match setting(TRANSFER_SPEED_LIMIT_KEY).map(|spec| spec.kind) {
        Some(SettingKind::Int { max, .. }) => u64::try_from(max).unwrap_or_default(),
        _ => 0,
    };
    let range = field.refused.then(|| {
        fit::prose(t!(
            "queue.speed_limit.invalid",
            min = format::count(rc_engine::MIN_SPEED_LIMIT / 1024),
            max = format::count(max)
        ))
        .color(tokens.status.danger)
        .width(Length::Fill)
    });
    Column::new()
        .push(entry.wrap())
        .extend(range.map(Element::from))
        .spacing(6)
        .into()
}

#[cfg(test)]
#[path = "speed_tests.rs"]
mod tests;
