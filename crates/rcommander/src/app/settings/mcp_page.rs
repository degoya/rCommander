//! What the MCP page draws below its schema rows: the access token on the tab Server, the rule of
//! each tool class on the tab Approvals.
//!
//! The token is never shown: it is copied to the clipboard or replaced, and a new one is in
//! force at once (the server restarts with it). Nothing on this page can be changed over MCP.

use iced::{
    Alignment, Element,
    widget::{Column, button, row},
};
use rc_mcp::Rule;
use rcubes::input;

use super::{
    SettingsMessage,
    draft::{Draft, POLICY_CLASSES, rule_of, rules_for},
    view::{hint, label},
    wrap,
};
use crate::{
    app::{Message, mcp_confirm::class_title},
    i18n::t,
    theme::{self, Tokens, focus, icon::Icon, layout},
};

fn rule_title(rule: Rule) -> &'static str {
    match rule {
        Rule::Allowed => t!("settings.mcp.rule.allowed"),
        Rule::Ask => t!("settings.mcp.rule.ask"),
        Rule::Deny => t!("settings.mcp.rule.deny"),
    }
}

/// A button of the token, with the access key its label marks.
fn token_button<'a>(
    icon: Option<Icon>,
    title: &'static str,
    message: SettingsMessage,
) -> Element<'a, Message> {
    let look = theme::cubes::button(button::secondary).padding([6, 12]);
    layout::dialog_stop(icon, title, look, Some(wrap(message))).into()
}

/// The rule of each tool class.
pub(super) fn rules<'a>(draft: &'a Draft, tokens: &'static Tokens) -> Element<'a, Message> {
    let mut rules = Column::new()
        .spacing(8)
        .push(label(t!("settings.mcp.rights")))
        .push(hint(t!("settings.mcp.rights.help"), tokens));
    for class in POLICY_CLASSES {
        let current = rule_of(&draft.policy, class);
        let choose = move |rule| wrap(SettingsMessage::Rule(class, rule));
        let choices = rules_for(class)
            .iter()
            .map(|&rule| (rule, rule_title(rule)));
        let choices = input::radio(class_title(class), choices, Some(current))
            .on_choose(choose)
            .look(theme::cubes::setting_options())
            .beside(16.0)
            .bare();
        // A class's rules are one stop of the ring; the arrows choose (RC-080-16).
        let group = focus::pick(
            choices,
            class_title(class),
            rules_for(class),
            Some(&current),
            choose,
        );
        rules = rules.push(
            row![label(class_title(class)).width(120), group]
                .spacing(16)
                .align_y(Alignment::Center),
        );
    }
    rules
        .push(hint(t!("settings.mcp.protected_note"), tokens))
        .into()
}

/// The access token: copied or replaced, never shown.
pub(super) fn token<'a>(tokens: &'static Tokens) -> Element<'a, Message> {
    Column::new()
        .spacing(8)
        .push(label(t!("settings.mcp.token")))
        .push(hint(t!("settings.mcp.token.help"), tokens))
        .push(
            row![
                token_button(
                    Some(Icon::Copy),
                    t!("settings.mcp.copy_token"),
                    SettingsMessage::CopyToken
                ),
                token_button(
                    None,
                    t!("settings.mcp.rotate_token"),
                    SettingsMessage::RotateToken
                ),
            ]
            .spacing(8),
        )
        .push(hint(t!("settings.mcp.protected_note"), tokens))
        .into()
}
