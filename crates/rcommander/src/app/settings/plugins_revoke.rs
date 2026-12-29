//! "Revoke key..." and "Withdraw version..." at the selected plugin on the Plugins page
//! (RC-120-25): taking back the trust a person gave. Revoke key is offered for a signing key the
//! person confirmed (`PluginInfo::key_confirmed`, never a compiled-in root), Withdraw version for
//! the version that runs. Each opens a question on the page, as "Remove old versions..." does
//! (`plugins_old.rs`): what goes, that it stops at once and for good, and the answer and Cancel -
//! without access keys, as every trust question (`docs/design.md`); Enter answers, Escape
//! cancels. The answer runs `plugins.revoke_key` or `plugins.revoke_digest`, the engine unloads
//! what no longer verifies, and the list shows the plugin with the reason it does not run.

use iced::{
    Element, Length,
    widget::{column, container, row},
};
use rc_engine::{Chord, Command, PluginInfo};

use super::{
    plugins::{PluginsCall, PluginsMsg, PluginsPage, page_message},
    view::label,
};
use crate::{
    app::{Effect, Message},
    i18n::t,
    theme::{self, Tokens, fit, icon::Icon, layout, settle},
};

/// What the open question takes back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Revoke {
    /// The signing key with `fingerprint`, as plugin `plugin` (its name) is signed by it.
    Key { plugin: String, fingerprint: String },
    /// `version` of plugin `id`, named `plugin`.
    Version {
        id: String,
        plugin: String,
        version: String,
    },
}

/// A step of the question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevokeMsg {
    /// "Revoke key...": the question about the selected plugin's key opens.
    AskKey,
    /// "Withdraw version...": the question about the selected plugin's running version opens.
    AskVersion,
    /// The answer in the question: revoke or withdraw.
    Confirm,
    /// Cancel in the question: nothing changes.
    Cancel,
}

/// What `plugin` offers to take back while no command runs and no question is open: its key
/// when a person confirmed it, the version that runs when there is one.
fn offered(page: &PluginsPage, plugin: &PluginInfo, message: RevokeMsg) -> Option<Revoke> {
    if page.busy || page.revoke.is_some() || page.removal.is_some() {
        return None;
    }
    match message {
        RevokeMsg::AskKey => plugin
            .key_fingerprint
            .clone()
            .filter(|_| plugin.key_confirmed)
            .map(|fingerprint| Revoke::Key {
                plugin: plugin.name.clone(),
                fingerprint,
            }),
        RevokeMsg::AskVersion => plugin.version.clone().map(|version| Revoke::Version {
            id: plugin.id.clone(),
            plugin: plugin.name.clone(),
            version,
        }),
        RevokeMsg::Confirm | RevokeMsg::Cancel => None,
    }
}

/// A step of the question on `page`; the status line is `note`.
pub(super) fn update(
    page: &mut PluginsPage,
    note: &mut Option<(String, bool)>,
    message: RevokeMsg,
) -> Vec<Effect> {
    match message {
        RevokeMsg::AskKey | RevokeMsg::AskVersion => {
            let asked = page
                .selected
                .as_deref()
                .and_then(|id| page.plugin(id))
                .and_then(|plugin| offered(page, plugin, message));
            if asked.is_some() {
                page.revoke = asked;
            }
        }
        RevokeMsg::Cancel => page.revoke = None,
        RevokeMsg::Confirm => {
            if page.busy {
                return Vec::new();
            }
            let Some(revoke) = page.revoke.take() else {
                return Vec::new();
            };
            let (command, done) = match revoke {
                Revoke::Key { fingerprint, .. } => (
                    Command::RevokePluginKey { fingerprint },
                    t!("settings.plugins.key_revoked_note"),
                ),
                Revoke::Version { id, version, .. } => (
                    Command::RevokePluginDigest {
                        id,
                        version,
                        reason: None,
                    },
                    t!("settings.plugins.withdrawn_note"),
                ),
            };
            page.busy = true;
            *note = None;
            return vec![Effect::Plugins(PluginsCall::Change(
                Box::new(command),
                done,
            ))];
        }
    }
    Vec::new()
}

/// The question's keys: Enter answers, Escape cancels; `None` for every other key.
pub(super) fn key(
    page: &mut PluginsPage,
    note: &mut Option<(String, bool)>,
    chord: &Chord,
) -> Option<Vec<Effect>> {
    let message = match chord.key.as_str() {
        "Enter" => RevokeMsg::Confirm,
        "Escape" => RevokeMsg::Cancel,
        _ => return None,
    };
    Some(update(page, note, message))
}

/// "Revoke key..." and "Withdraw version...", each pressed only when `plugin` offers it.
pub fn buttons<'a>(page: &PluginsPage, plugin: &PluginInfo) -> Element<'a, Message> {
    let on = |message: RevokeMsg| {
        offered(page, plugin, message).map(|_| page_message(PluginsMsg::Revoke(message)))
    };
    row![
        layout::secondary_icon_button(
            Icon::Key,
            t!("settings.plugins.revoke_key"),
            on(RevokeMsg::AskKey),
        ),
        layout::secondary_icon_button(
            Icon::Stop,
            t!("settings.plugins.withdraw"),
            on(RevokeMsg::AskVersion),
        ),
    ]
    .spacing(layout::BUTTON_SPACING)
    .into()
}

/// The question: what is taken back, the key's fingerprint, that it stops at once and for good,
/// and the answer and Cancel.
pub fn question<'a>(revoke: &'a Revoke, tokens: &'static Tokens) -> Element<'a, Message> {
    let (asked, warning, answer, icon) = match revoke {
        Revoke::Key { plugin, .. } => (
            t!("settings.plugins.revoke_key_question", name = plugin),
            t!("settings.plugins.revoke_key_warning"),
            t!("settings.plugins.revoke_confirm"),
            Icon::Key,
        ),
        Revoke::Version {
            plugin, version, ..
        } => (
            t!(
                "settings.plugins.withdraw_question",
                name = plugin,
                version = version
            ),
            t!("settings.plugins.withdraw_warning"),
            t!("settings.plugins.withdraw_confirm"),
            Icon::Stop,
        ),
    };
    let asked_about = asked.clone();
    let mut lines = column![label(asked)].spacing(4);
    if let Revoke::Key { fingerprint, .. } = revoke {
        lines = lines.push(fit::cut(
            fingerprint.clone(),
            theme::MONO_FONT,
            None,
            1,
            tokens,
        ));
    }
    let buttons = layout::button_row(
        None,
        [
            layout::secondary_icon_button(
                icon,
                answer,
                Some(page_message(PluginsMsg::Revoke(RevokeMsg::Confirm))),
            ),
            layout::secondary_icon_button(
                Icon::Close,
                t!("settings.plugins.revoke_cancel"),
                Some(page_message(PluginsMsg::Revoke(RevokeMsg::Cancel))),
            ),
        ],
        [Element::from(
            fit::prose(warning).color(tokens.status.danger),
        )],
    );
    let asked = container(lines.push(buttons))
        .padding(10)
        .style(move |_| theme::header(tokens))
        .width(Length::Fill);
    settle::question(asked_about, asked)
}

#[cfg(test)]
#[path = "plugins_revoke_tests.rs"]
mod tests;
