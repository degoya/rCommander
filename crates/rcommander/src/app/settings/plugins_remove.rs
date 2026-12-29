//! "Remove version..." at the selected plugin on the Plugins page (RC-130-55): the version chosen
//! in the list beside the button goes only after a question on the page, as "Remove old
//! versions..." (`plugins_old.rs`) and "Revoke key..." (`plugins_revoke.rs`) ask. It names the
//! plugin and the version and says what follows as the listing knows it: whether the version runs
//! now and whether another takes its place, whether the plugin goes with it, that the next start
//! installs a version rCommander ships again, and what stays stored. Enter removes, Escape
//! cancels, without access keys as the page's other questions.
//!
//! The answer removes what the question named, by plugin and version, whatever is chosen or
//! listed by then. A new listing keeps the question while it would be asked in the same words
//! ([`relisted`]); another plugin, version, tab or page closes it.

use iced::{
    Element, Length,
    widget::{column, container},
};
use rc_engine::{Chord, Command, PluginInfo};

use super::{
    find,
    plugins::{PluginsCall, PluginsMsg, PluginsPage, page_message},
    view::label,
};
use crate::{
    app::{Effect, Message},
    i18n::t,
    theme::{self, Tokens, fit, icon::Icon, layout, settle},
};

/// The id of the question's container, scrolled into view when it opens.
const QUESTION: &str = "settings.plugins.remove_question";

/// What removing a version does to its plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum After {
    /// It is the only installed version: the plugin goes with it.
    Gone,
    /// It runs now; another installed version takes its place.
    Replaced,
    /// It runs now, and no other installed version can.
    Stops,
    /// It would run from the next start.
    Waiting,
    /// It does not run now.
    Idle,
}

/// The version the open question removes, and what the question says of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removal {
    pub id: String,
    /// The plugin's name.
    pub plugin: String,
    pub version: String,
    pub after: After,
    /// It came with rCommander.
    pub bundled: bool,
}

/// A step of the question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoveMsg {
    /// "Remove version...": the question about the chosen version opens.
    Ask,
    /// Remove, in the question.
    Confirm,
    /// Cancel, in the question: nothing is removed.
    Cancel,
}

/// The question about `version` of `plugin`; `None` when it is not installed or an open viewer
/// holds it.
fn removal(plugin: &PluginInfo, version: &str) -> Option<Removal> {
    let entry = plugin
        .versions
        .iter()
        .find(|entry| entry.version == version && !entry.in_use)?;
    let others = || plugin.versions.iter().filter(move |other| *other != entry);
    let after = if others().next().is_none() {
        After::Gone
    } else if plugin.version.as_deref() == Some(version) {
        // What the engine runs next: any version but a refused or a staged one.
        let next = |state: &str| state != "refused" && state != "staged";
        if others().any(|other| next(&other.state)) {
            After::Replaced
        } else {
            After::Stops
        }
    } else if entry.state == "pending" {
        After::Waiting
    } else {
        After::Idle
    };
    Some(Removal {
        id: plugin.id.clone(),
        plugin: plugin.name.clone(),
        version: entry.version.clone(),
        after,
        bundled: entry.bundled,
    })
}

/// The question "Remove version..." opens: about the selected plugin's chosen version, while no
/// command runs and no other question is open.
fn offered(page: &PluginsPage) -> Option<Removal> {
    if page.busy || page.removal.is_some() || page.revoke.is_some() || page.old.asking {
        return None;
    }
    let plugin = page.plugin(page.selected.as_deref()?)?;
    removal(plugin, page.version.as_deref()?)
}

/// A new listing is in `page`: the question stays open only while the version is still there and
/// the question would say the same; a chosen version that is gone is no longer chosen.
pub(super) fn relisted(page: &mut PluginsPage) {
    let plugin = page.selected.as_deref().and_then(|id| page.plugin(id));
    let of = |version: &str| plugin.and_then(|plugin| removal(plugin, version));
    let kept = page
        .removal
        .clone()
        .filter(|asked| of(&asked.version).as_ref() == Some(asked));
    let version = page.version.clone().filter(|chosen| of(chosen).is_some());
    page.removal = kept;
    page.version = version;
}

/// A step of the question on `page`; the status line is `note`.
pub(super) fn update(
    page: &mut PluginsPage,
    note: &mut Option<(String, bool)>,
    message: RemoveMsg,
) -> Vec<Effect> {
    match message {
        RemoveMsg::Ask => {
            let Some(asked) = offered(page) else {
                return Vec::new();
            };
            page.removal = Some(asked);
            vec![Effect::Task(find::reveal(QUESTION))]
        }
        RemoveMsg::Cancel => {
            page.removal = None;
            Vec::new()
        }
        RemoveMsg::Confirm => {
            if page.busy {
                return Vec::new();
            }
            let Some(Removal { id, version, .. }) = page.removal.take() else {
                return Vec::new();
            };
            page.version = None;
            page.busy = true;
            *note = None;
            vec![Effect::Plugins(PluginsCall::Change(
                Box::new(Command::RemovePlugin { id, version }),
                t!("settings.plugins.removed"),
            ))]
        }
    }
}

/// The question's keys: Enter removes, Escape cancels; `None` for every other key.
pub(super) fn key(
    page: &mut PluginsPage,
    note: &mut Option<(String, bool)>,
    chord: &Chord,
) -> Option<Vec<Effect>> {
    let message = match chord.key.as_str() {
        "Enter" => RemoveMsg::Confirm,
        "Escape" => RemoveMsg::Cancel,
        _ => return None,
    };
    Some(update(page, note, message))
}

/// "Remove version...", pressed only with a version that can go.
pub fn button<'a>(page: &PluginsPage) -> Element<'a, Message> {
    layout::secondary_icon_button(
        Icon::Delete,
        t!("settings.plugins.remove"),
        offered(page).map(|_| page_message(PluginsMsg::Remove(RemoveMsg::Ask))),
    )
}

/// The question: the plugin and the version, what follows, and Remove and Cancel.
pub fn question<'a>(removal: &Removal, tokens: &'static Tokens) -> Element<'a, Message> {
    let after = match removal.after {
        After::Gone => t!("settings.plugins.remove_gone"),
        After::Replaced => t!("settings.plugins.remove_replaced"),
        After::Stops => t!("settings.plugins.remove_stops"),
        After::Waiting => t!("settings.plugins.remove_waiting"),
        After::Idle => t!("settings.plugins.remove_idle"),
    };
    let mut lines = column![
        label(t!(
            "settings.plugins.remove_question",
            name = removal.plugin,
            version = removal.version
        )),
        fit::prose(after),
    ]
    .spacing(4);
    if removal.bundled {
        lines = lines.push(fit::prose(t!("settings.plugins.remove_bundled")));
    }
    let on = |message: RemoveMsg| Some(page_message(PluginsMsg::Remove(message)));
    let buttons = layout::button_row(
        None,
        [
            layout::secondary_icon_button(
                Icon::Delete,
                t!("settings.plugins.remove_confirm"),
                on(RemoveMsg::Confirm),
            ),
            layout::secondary_icon_button(
                Icon::Close,
                t!("settings.plugins.remove_cancel"),
                on(RemoveMsg::Cancel),
            ),
        ],
        [Element::from(
            fit::prose(t!("settings.plugins.remove_warning")).color(tokens.status.danger),
        )],
    );
    let asked = container(lines.push(buttons))
        .id(QUESTION)
        .padding(10)
        .style(move |_| theme::header(tokens))
        .width(Length::Fill);
    settle::question(("remove", &removal.plugin, &removal.version), asked)
}

#[cfg(test)]
#[path = "plugins_remove_tests.rs"]
mod tests;
