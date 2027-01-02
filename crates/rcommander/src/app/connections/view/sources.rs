//! Under the form of a stored connection: for each secret it uses, "from" the vault or a secret
//! source, the entry it is mapped to, and the search that maps it (`connections/sources.rs`) -
//! an SSH connection's one-time code from a password manager among them (RC-060-08); for a PAM
//! system that lends, the reason the next checkout hands over (RC-100-38).

use std::fmt;

use iced::{
    Alignment, Element, Length,
    widget::{Column, button, row},
};
use rc_engine::SecretKind;
use rcubes::float::Select;

use super::{field, hint, label, wrap};
use crate::{
    app::{
        Message,
        connections::{
            ConnMsg, ConnectionManager,
            form::Form,
            sources::{
                SOURCE_QUERY_FIELD, SOURCE_REASON_FIELD, SourceMsg, SourcePanel, SourceSearch,
            },
        },
    },
    i18n::t,
    theme::{self, Tokens, fit, focus, icon::Icon, layout},
};

/// The width of the labels in front of the choices.
const LABEL_WIDTH: f32 = 150.0;

/// A choice of the list: the vault, or a source by its name and state.
#[derive(Debug, Clone, PartialEq)]
struct From(Option<String>, String);

impl fmt::Display for From {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.1)
    }
}

fn source(message: SourceMsg) -> Message {
    wrap(ConnMsg::Source(message))
}

/// The panel; nothing while no source is installed.
pub(super) fn panel<'a>(
    manager: &'a ConnectionManager,
    form: &'a Form,
    tokens: &'static Tokens,
) -> Option<Element<'a, Message>> {
    let panel = &manager.sources;
    if panel.sources.is_empty() {
        return None;
    }
    let kinds = panel.kinds(form);
    if kinds.is_empty() {
        return None;
    }
    let mut lines = Column::new()
        .spacing(6)
        .push(label(t!("connections.source.title")).font(theme::UI_FONT_STRONG));
    for kind in kinds {
        let mapped = panel.mapping(kind);
        let searching = panel
            .search
            .as_ref()
            .filter(|search| search.kind == Some(kind));
        let current = searching
            .map(|search| Some(search.source.clone()))
            .unwrap_or_else(|| mapped.map(|mapping| mapping.source.clone()));
        let choices = options(panel, kind);
        let selected = choices.iter().find(|option| option.0 == current).cloned();
        let id = choice_id(kind);
        let pick = move |picked: From| source(SourceMsg::From(kind, picked.0));
        let moves = focus::moves(&choices, selected.as_ref(), &pick);
        let list = Select::new(kind_label(kind), choices, selected, pick)
            .look(theme::cubes::choice())
            .width(260);
        let choice = focus::Stop::pick(list, id, moves).id(id);
        lines = lines.push(layout::label_row(
            LABEL_WIDTH,
            label(kind_label(kind)),
            choice,
        ));
        if let Some(mapping) = mapped.filter(|_| searching.is_none()) {
            let entry = t!("connections.source.entry", label = mapping.entry_label);
            lines = lines.push(indented(fit::cut(entry, theme::UI_FONT, None, 1, tokens)));
        }
        if let Some(search) = searching {
            lines = lines.push(search_block(search, tokens));
        }
    }
    if panel.wants_reason() {
        lines = lines.push(reason_row(panel));
    }
    Some(lines.into())
}

/// The choices of the secret `kind`: the vault, then each source offered for it by its name and
/// state.
fn options(panel: &SourcePanel, kind: SecretKind) -> Vec<From> {
    let mut options = vec![From(None, t!("connections.source.vault").to_owned())];
    options.extend(panel.offered(kind).map(|info| {
        From(
            Some(info.source.clone()),
            t!(
                "connections.source.option",
                name = info.name,
                state = state_label(&info.state)
            ),
        )
    }));
    options
}

/// The reason a PAM system is given at the next checkout, and Set, which hands it over.
fn reason_row(panel: &SourcePanel) -> Element<'_, Message> {
    row![
        label(t!("connections.source.reason")).width(LABEL_WIDTH),
        field(
            t!("connections.source.reason"),
            t!("connections.source.reason_hint"),
            &panel.reason
        )
        .id(SOURCE_REASON_FIELD)
        .on_input(|text| source(SourceMsg::Reason(text)))
        .on_submit(source(SourceMsg::SetReason)),
        layout::secondary_icon_button(
            Icon::Confirm,
            t!("connections.source.reason_set"),
            Some(source(SourceMsg::SetReason)),
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

/// The search field, its button, an error or the entries found, each a button that maps it.
fn search_block<'a>(search: &'a SourceSearch, tokens: &'static Tokens) -> Element<'a, Message> {
    let mut block = Column::new().spacing(4).push(
        row![
            // field-label: the Search button beside it names it; the placeholder is a hint
            field(
                t!("connections.source.query"),
                t!("connections.source.query"),
                &search.query
            )
            .id(SOURCE_QUERY_FIELD)
            .on_input(|text| source(SourceMsg::Query(text)))
            .on_submit(source(SourceMsg::Search)),
            layout::secondary_icon_button(
                Icon::Search,
                t!("connections.source.search"),
                Some(source(SourceMsg::Search)),
            ),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    );
    if let Some(error) = &search.error {
        block = block.push(fit::prose(error.as_str()).color(tokens.status.danger));
    } else if search.searched && search.entries.is_empty() {
        block = block.push(hint(t!("connections.source.none_found").to_owned(), tokens));
    }
    for (at, entry) in search.entries.iter().enumerate() {
        let mut text = entry.title.clone();
        for part in [&entry.user, &entry.url].into_iter().flatten() {
            text.push_str(" \u{00b7} ");
            text.push_str(part);
        }
        let pick = source(SourceMsg::Pick(at));
        block = block.push(focus::button(
            button(fit::cut(text, theme::UI_FONT, None, 1, tokens))
                .width(Length::Fill)
                .padding([4, 10])
                .style(button::secondary)
                .on_press(pick.clone()),
            &entry.id,
            Some(pick),
        ));
    }
    indented(block.into())
}

fn indented(content: Element<'_, Message>) -> Element<'_, Message> {
    layout::indented(LABEL_WIDTH, content)
}

fn choice_id(kind: SecretKind) -> &'static str {
    match kind {
        SecretKind::Password => "rcommander.connections.source_password",
        SecretKind::Key => "rcommander.connections.source_key",
        SecretKind::Passphrase => "rcommander.connections.source_passphrase",
        // The one-time code a password manager makes (RC-060-08).
        SecretKind::TotpSeed => "rcommander.connections.source_totp_seed",
    }
}

fn kind_label(kind: SecretKind) -> &'static str {
    match kind {
        SecretKind::Password => t!("connections.source.password"),
        SecretKind::Key => t!("connections.source.key"),
        SecretKind::Passphrase => t!("connections.source.passphrase"),
        SecretKind::TotpSeed => t!("connections.source.totp"),
    }
}

pub(super) fn state_label(state: &str) -> &'static str {
    match state {
        "ready" => t!("connections.source.state.ready"),
        "locked" => t!("connections.source.state.locked"),
        "unreachable" => t!("connections.source.state.unreachable"),
        "unlicensed" => t!("connections.source.state.unlicensed"),
        _ => t!("connections.source.state.failed"),
    }
}
