//! The question before a key is entered on a server, and how it ended
//! (`connections/key_setup.rs`, RC-130-82).

use iced::{
    Alignment, Element, Length,
    widget::{Column, column, row, scrollable},
};
use rc_engine::{
    KeyLineState, KeyPlace, KeySetupPlan, KeySetupReport, KeySetupStep, KeySignIn, KeyStop,
    KeyTrouble,
};

use super::{label, wrap};
use crate::{
    app::{
        Message,
        connections::{
            ConnMsg,
            key_setup::{KeySetup, KeySetupMsg, SAFE_ID, adds, sign_in},
        },
    },
    i18n::t,
    theme::{self, Tokens, fit, icon::Icon, layout, settle},
};

/// The width a line of text gets.
const TEXT_WIDTH: f32 = 520.0;

fn say(message: KeySetupMsg) -> Message {
    wrap(ConnMsg::KeySetup(message))
}

/// The question or the result, in place of the form.
pub(super) fn pane<'a>(shown: &'a KeySetup, tokens: &'static Tokens) -> Element<'a, Message> {
    match shown {
        KeySetup::Asked { plan, running } => question(plan, *running, tokens),
        KeySetup::Done(report) => result(report, tokens),
    }
}

/// The title over `name`.
fn head<'a>(name: &'a str) -> Column<'a, Message> {
    column![
        label(t!("connections.key_setup.title")).font(theme::UI_FONT_STRONG),
        fit::prose(name).font(theme::UI_FONT_STRONG),
    ]
    .spacing(10)
    .max_width(TEXT_WIDTH)
}

/// `text`, which scrolls in the height that is left, over what always shows: the buttons.
fn over<'a>(text: Column<'a, Message>, below: Element<'a, Message>) -> Element<'a, Message> {
    column![
        // Beside the text, not on it, the scrollbar.
        scrollable(text.padding([0, 12])).height(Length::Fill),
        below
    ]
    .spacing(10)
    .max_width(TEXT_WIDTH)
    .into()
}

/// The line for the server, exactly as it is.
fn exact<'a>(line: &'a str) -> Element<'a, Message> {
    fit::prose(line).font(theme::MONO_FONT).into()
}

fn copy<'a>() -> Element<'a, Message> {
    layout::secondary_icon_button(
        Icon::Copy,
        t!("connections.key_setup.copy"),
        Some(say(KeySetupMsg::Copy)),
    )
}

fn question<'a>(
    plan: &'a KeySetupPlan,
    running: bool,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let mut body = head(&plan.name).push(fit::prose(address(plan)));
    if !plan.hops.is_empty() {
        let chain = plan.hops.join(" \u{2192} ");
        body = body.push(fit::hint(
            t!("connections.jump_chain", chain = chain),
            tokens,
        ));
    }
    let key = if plan.new_key {
        t!("connections.key_setup.new_key")
    } else {
        t!("connections.key_setup.stored_key")
    };
    body = body
        .push(fit::prose(step(plan.step)))
        .push(exact(&plan.line))
        .push(copy())
        .push(fit::hint(key, tokens))
        .push(fit::hint(t!("connections.key_setup.then"), tokens));
    if running {
        let text = t!("connections.key_setup.running");
        let waits = row![theme::cubes::spinner(text, tokens.accent), fit::prose(text)]
            .spacing(8)
            .align_y(Alignment::Center);
        return over(body, waits.into());
    }
    let name = ("key setup", plan.question);
    let yes = if adds(plan) {
        t!("connections.key_setup.add")
    } else {
        t!("connections.key_setup.try")
    };
    let buttons = layout::button_row(
        Some(layout::primary_icon_button(
            Icon::Key,
            yes,
            Some(say(KeySetupMsg::Accept)),
        )),
        [layout::secondary_button_with_id(
            SAFE_ID,
            t!("connections.vault.cancel"),
            Some(say(KeySetupMsg::Leave)),
        )],
        [],
    );
    settle::question(name, over(body, buttons))
}

fn result<'a>(report: &'a KeySetupReport, tokens: &'static Tokens) -> Element<'a, Message> {
    let works = report.sign_in == KeySignIn::Works;
    let mut body = head(&report.name);
    if let Some(text) = line_state(report.state, works) {
        body = body.push(fit::prose(text));
    }
    let sign_in = fit::prose(sign_in(&report.sign_in));
    body = body.push(if works {
        sign_in
    } else {
        sign_in.color(tokens.status.danger)
    });
    if !works {
        body = body.push(exact(&report.line)).push(copy());
    }
    let buttons = layout::button_row(
        None,
        [layout::secondary_button_with_id(
            SAFE_ID,
            t!("connections.close"),
            Some(say(KeySetupMsg::Leave)),
        )],
        [],
    );
    over(body, buttons)
}

/// `user@host:port`, as far as it is known; an IPv6 address stands in brackets.
fn address(plan: &KeySetupPlan) -> String {
    let host = if plan.host.contains(':') {
        format!("[{}]", plan.host)
    } else {
        plan.host.clone()
    };
    if plan.user.is_empty() {
        format!("{host}:{}", plan.port)
    } else {
        format!("{}@{host}:{}", plan.user, plan.port)
    }
}

/// What a yes does about the line that follows.
fn step(step: KeySetupStep) -> String {
    match step {
        KeySetupStep::Append => t!("connections.key_setup.append").to_owned(),
        KeySetupStep::Present => t!("connections.key_setup.present").to_owned(),
        KeySetupStep::ByHand(stop) => {
            t!("connections.key_setup.by_hand", reason = reason(stop))
        }
    }
}

/// Why rCommander does not write there.
fn reason(stop: KeyStop) -> String {
    let path = stop.place.path();
    match stop.trouble {
        KeyTrouble::Link => t!("connections.key_setup.stop.link", path = path),
        KeyTrouble::WrongKind if stop.place == KeyPlace::File => {
            t!("connections.key_setup.stop.no_file", path = path)
        }
        KeyTrouble::WrongKind => t!("connections.key_setup.stop.no_folder", path = path),
        KeyTrouble::OtherOwner => t!("connections.key_setup.stop.owner", path = path),
        KeyTrouble::OpenToOthers => t!("connections.key_setup.stop.open", path = path),
        KeyTrouble::Unknown => t!("connections.key_setup.stop.unknown", path = path),
        KeyTrouble::TooLarge => t!("connections.key_setup.stop.large", path = path),
    }
}

/// What became of the line; nothing where the sign-in that `works` says all there is to say.
fn line_state(state: KeyLineState, works: bool) -> Option<String> {
    match state {
        KeyLineState::Added => Some(t!("connections.key_setup.line.added").to_owned()),
        KeyLineState::Present => Some(t!("connections.key_setup.line.present").to_owned()),
        _ if works => None,
        KeyLineState::ByHand(stop) => Some(t!(
            "connections.key_setup.line.by_hand",
            reason = reason(stop)
        )),
        KeyLineState::Refused => Some(t!("connections.key_setup.line.refused").to_owned()),
        KeyLineState::Unknown => Some(t!("connections.key_setup.line.unknown").to_owned()),
    }
}

#[cfg(test)]
#[path = "key_setup_tests.rs"]
mod tests;
