//! The settings' Plugins page (RC-100-09, `docs/plugins.md` "Installation and lifecycle"): the
//! installed plugins with their versions, switch, health, key and log; "Install..." with the
//! preview of a package before anything is written; Enable, Disable, Roll back, Resume, Remove;
//! and a plugin's own `[[settings]]` - the page's tab "Installed". The master switch, the crash
//! limit, the output limit, the token colours, the associations and development mode are schema
//! rows on its tab "Settings" (RC-100-20, `tabs.rs`); a package's preview turns to "Installed".
//!
//! Every action is a registry command run as a [`PluginsCall`] - `plugins.list`, `.preview`,
//! `.install`, `.enable`, `.disable`, `.rollback`, `.resume`, `.remove` ("Remove version...",
//! `plugins_remove.rs`), `.remove_old` ("Remove old versions...", `plugins_old.rs`), `.revoke_key`, `.revoke_digest` ("Revoke key...",
//! "Withdraw version...", `plugins_revoke.rs`) - except a plugin's own setting, which only the
//! window sets (`Engine::set_plugin_setting`). An unknown signing key is trusted only by
//! installing from the preview that showed its fingerprint.

use std::collections::BTreeMap;

use rc_db::{PluginExecution, PluginExecutionSummary};
use rc_engine::{
    Command, Engine, FilesystemInfo, KeyStatus, OldVersion, Outcome, PackagePreview, PluginInfo,
    PluginVersionRef, PluginsOutcome,
};

use super::{
    Page, SettingsMessage, Tab,
    plugins_old::{self, OldMsg, OldVersions},
    plugins_remove::{self, Removal, RemoveMsg},
    plugins_revoke::{self, Revoke, RevokeMsg},
    wrap,
};
use crate::{
    app::{App, Effect, Message},
    i18n::{error_text, t},
};

/// A package's preview, shown before anything is installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    pub path: String,
    /// The SHA-256 of the file the preview read; Install names it, so the engine refuses a
    /// package swapped since (RC-080-53).
    pub digest: String,
    pub preview: PackagePreview,
    pub installable: bool,
    pub installed_versions: Vec<String>,
    pub added_permissions: Vec<String>,
    /// The tree a file-system or connection plugin shows, with its scheme and rights.
    pub filesystem: Option<FilesystemInfo>,
}

/// The selected plugin's calls as `plugins.list` answers them (RC-100-75).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Calls {
    /// What every retained call adds up to.
    pub summary: Option<PluginExecutionSummary>,
    /// The latest calls, newest first: at most `shown`.
    pub latest: Vec<PluginExecution>,
    /// `plugins.recent_calls_shown`: 0 leaves the list out.
    pub shown: u32,
}

/// What the page keeps while the dialog is open.
#[derive(Debug, Default)]
pub struct PluginsPage {
    /// The installed plugins by name; `None` until read.
    pub plugins: Option<Vec<PluginInfo>>,
    /// The plugin whose details - versions, log, settings - are shown.
    pub selected: Option<String>,
    /// The summary of its calls and the latest of them.
    pub calls: Calls,
    /// The latest calls are open; closed again for another plugin (RC-100-75).
    pub calls_open: bool,
    /// The package path, typed or chosen with "Browse...".
    pub path: String,
    /// The preview of the package at `path`, while it is open.
    pub preview: Option<Box<Preview>>,
    /// The selected plugin's own settings as edited, by name.
    pub drafts: BTreeMap<String, String>,
    /// The version of the selected plugin Remove takes.
    pub version: Option<String>,
    /// A command runs; the page's buttons wait.
    pub busy: bool,
    /// The secret sources among them and whether each answers (RC-100-36).
    pub sources: Vec<rc_engine::secret_sources::SecretSourceInfo>,
    /// The old versions "Remove old versions..." takes, and its question (RC-110-55).
    pub old: OldVersions,
    /// The open question before revoking a key or withdrawing a version (RC-120-25).
    pub revoke: Option<Revoke>,
    /// The open question before one version is removed (RC-130-55).
    pub removal: Option<Removal>,
}

impl PluginsPage {
    pub fn plugin(&self, id: &str) -> Option<&PluginInfo> {
        self.plugins
            .as_deref()?
            .iter()
            .find(|plugin| plugin.id == id)
    }

    fn selected_plugin(&self) -> Option<&PluginInfo> {
        self.plugin(self.selected.as_deref()?)
    }
}

#[derive(Debug, Clone)]
pub enum PluginsMsg {
    /// The package path, typed or chosen.
    Path(String),
    /// "Install...": the preview of the package at the path.
    Preview,
    /// Install from the preview, trusting the key it showed.
    Install,
    /// Close the preview without installing.
    CancelPreview,
    Select(String),
    /// Switch a plugin on (`true`) or off.
    Enable(String, bool),
    Rollback(String),
    Resume(String),
    /// The version of the selected plugin Remove takes.
    Version(String),
    /// "Remove version..." for the chosen version of the selected plugin, and its question
    /// (RC-130-55).
    Remove(RemoveMsg),
    /// A plugin setting of the selected plugin, as edited.
    Setting(String, String),
    /// Store the selected plugin's edited settings.
    SaveSettings,
    /// Open or close the latest calls.
    ToggleCalls,
    /// "Remove old versions..." and its question (RC-110-55).
    Old(OldMsg),
    /// "Revoke key...", "Withdraw version..." and their question (RC-120-25).
    Revoke(RevokeMsg),
    Answered(Box<PluginsAnswer>),
}

pub fn page_message(message: PluginsMsg) -> Message {
    wrap(SettingsMessage::Plugins(message))
}

/// A call for the engine; its answer comes back to the page.
#[derive(Debug)]
pub enum PluginsCall {
    List {
        selected: Option<String>,
    },
    Preview(String),
    /// A command that changes a plugin; the note to show when it worked, in the person's
    /// language.
    Change(Box<Command>, &'static str),
    /// A plugin's own settings, `(name, value)` each.
    Settings {
        id: String,
        values: Vec<(String, String)>,
    },
    /// The old versions the question showed, removed (RC-110-55).
    RemoveOld(Vec<PluginVersionRef>),
}

/// The listing: plugins, the selected one's calls, the secret sources' states, and the old
/// versions with those of them an open viewer holds.
type Listed = (
    Vec<PluginInfo>,
    Calls,
    Vec<rc_engine::secret_sources::SecretSourceInfo>,
    (Vec<OldVersion>, Vec<OldVersion>),
);

/// What became of a [`PluginsCall`].
#[derive(Debug, Clone)]
pub enum PluginsAnswer {
    Listed(Result<Listed, &'static str>),
    Previewed(Result<Box<Preview>, &'static str>),
    /// The note, or the refusal's code.
    Changed(Result<&'static str, &'static str>),
    /// The old versions removed: the note with their number, or the refusal's code.
    RemovedOld(Result<String, &'static str>),
}

impl PluginsCall {
    pub async fn run(self, engine: Engine) -> Message {
        let answer = match self {
            Self::List { selected } => PluginsAnswer::Listed(list(&engine, selected).await),
            Self::Preview(path) => PluginsAnswer::Previewed(
                match dispatch(&engine, Command::PreviewPlugin { path }).await {
                    Ok(PluginsOutcome::Preview {
                        path,
                        digest,
                        preview,
                        installable,
                        installed_versions,
                        added_permissions,
                        filesystem,
                    }) => Ok(Box::new(Preview {
                        path,
                        digest,
                        preview,
                        installable,
                        installed_versions,
                        added_permissions,
                        filesystem,
                    })),
                    Ok(_) => Err("plugin_invalid"),
                    Err(code) => Err(code),
                },
            ),
            Self::Change(command, note) => {
                PluginsAnswer::Changed(dispatch(&engine, *command).await.map(|_| note))
            }
            Self::Settings { id, values } => {
                let mut saved = Ok(t!("settings.plugins.setting_saved"));
                for (name, value) in values {
                    if let Err(error) = engine.set_plugin_setting(&id, &name, &value).await {
                        saved = Err(error.code());
                        break;
                    }
                }
                PluginsAnswer::Changed(saved)
            }
            Self::RemoveOld(versions) => {
                PluginsAnswer::RemovedOld(plugins_old::remove(&engine, versions).await)
            }
        };
        page_message(PluginsMsg::Answered(Box::new(answer)))
    }
}

async fn dispatch(engine: &Engine, command: Command) -> Result<PluginsOutcome, &'static str> {
    match engine.dispatch(command).await {
        Ok(Outcome::Plugins(outcome)) => Ok(*outcome),
        Ok(_) => Err("plugin_invalid"),
        Err(error) => Err(error.code()),
    }
}

/// Every plugin, and the calls of the selected one when it is still installed.
async fn list(engine: &Engine, selected: Option<String>) -> Result<Listed, &'static str> {
    let PluginsOutcome::List { plugins, .. } =
        dispatch(engine, Command::ListPlugins { id: None }).await?
    else {
        return Err("plugin_invalid");
    };
    let calls = match selected.filter(|id| plugins.iter().any(|plugin| plugin.id == *id)) {
        Some(id) => match dispatch(engine, Command::ListPlugins { id: Some(id) }).await? {
            PluginsOutcome::List {
                executions,
                summary,
                calls_shown,
                ..
            } => Calls {
                summary,
                latest: executions,
                shown: calls_shown,
            },
            _ => Calls::default(),
        },
        None => Calls::default(),
    };
    // A source that cannot be asked is only not marked.
    let sources = match engine
        .dispatch(Command::ListSecretSources {
            connection_id: None,
        })
        .await
    {
        Ok(Outcome::SecretSources(outcome)) => match *outcome {
            rc_engine::SecretSourcesOutcome::Sources { sources, .. } => sources,
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    let old = plugins_old::listed(engine).await;
    Ok((plugins, calls, sources, old))
}

fn call(call: PluginsCall) -> Vec<Effect> {
    vec![Effect::Plugins(call)]
}

impl App {
    /// The page was turned to: its list is read (again).
    pub(super) fn plugins_shown(&mut self) -> Vec<Effect> {
        let Some(dialog) = self.settings.as_mut() else {
            return Vec::new();
        };
        if dialog.page != Page::Plugins {
            return Vec::new();
        }
        let selected = dialog.plugins.selected.clone();
        call(PluginsCall::List { selected })
    }

    /// A message of the page.
    pub(super) fn plugins_message(&mut self, message: PluginsMsg) -> Vec<Effect> {
        // The preview is shown on "Installed", whichever tab was chosen.
        if let PluginsMsg::Answered(answer) = &message
            && matches!(**answer, PluginsAnswer::Previewed(Ok(_)))
        {
            self.settings_tabs.choose(Tab::Installed);
        }
        let Some(dialog) = self.settings.as_mut() else {
            return Vec::new();
        };
        let page = &mut dialog.plugins;
        let change = |page: &mut PluginsPage, command: Command, note: &'static str| {
            page.busy = true;
            call(PluginsCall::Change(Box::new(command), note))
        };
        match message {
            PluginsMsg::Path(path) => page.path = path,
            PluginsMsg::Preview => {
                let path = page.path.trim().to_owned();
                if !page.busy && !path.is_empty() {
                    page.busy = true;
                    dialog.note = None;
                    return call(PluginsCall::Preview(path));
                }
            }
            PluginsMsg::CancelPreview => page.preview = None,
            PluginsMsg::Install => {
                let Some(shown) = page.preview.as_ref().filter(|shown| shown.installable) else {
                    return Vec::new();
                };
                // The fingerprint the person saw, for a key nobody trusted yet.
                let fingerprint = (shown.preview.key == KeyStatus::Untrusted)
                    .then(|| shown.preview.fingerprint.clone())
                    .flatten();
                let command = Command::InstallPlugin {
                    path: shown.path.clone(),
                    fingerprint,
                    digest: shown.digest.clone(),
                };
                let id = shown.preview.id.clone();
                if !page.busy {
                    page.selected = Some(id);
                    return change(page, command, t!("settings.plugins.installed"));
                }
            }
            PluginsMsg::Select(id) => {
                if page.selected.as_deref() != Some(id.as_str()) {
                    page.calls_open = false;
                }
                page.selected = Some(id.clone());
                page.drafts.clear();
                page.version = None;
                page.revoke = None;
                page.removal = None;
                return call(PluginsCall::List { selected: Some(id) });
            }
            PluginsMsg::Enable(id, on) if !page.busy => {
                let (command, note) = if on {
                    (Command::EnablePlugin { id }, t!("settings.plugins.enabled"))
                } else {
                    (
                        Command::DisablePlugin { id },
                        t!("settings.plugins.disabled"),
                    )
                };
                return change(page, command, note);
            }
            PluginsMsg::Rollback(id) if !page.busy => {
                return change(
                    page,
                    Command::RollbackPlugin { id },
                    t!("settings.plugins.rolled_back"),
                );
            }
            PluginsMsg::Resume(id) if !page.busy => {
                return change(
                    page,
                    Command::ResumePlugin { id },
                    t!("settings.plugins.resumed"),
                );
            }
            PluginsMsg::Version(version) => {
                page.version = Some(version);
                page.removal = None;
            }
            PluginsMsg::Remove(message) => {
                return plugins_remove::update(page, &mut dialog.note, message);
            }
            PluginsMsg::Setting(name, value) => {
                page.drafts.insert(name, value);
            }
            PluginsMsg::ToggleCalls => page.calls_open = !page.calls_open,
            PluginsMsg::Old(message) => {
                return plugins_old::update(page, &mut dialog.note, message);
            }
            PluginsMsg::Revoke(message) => {
                return plugins_revoke::update(page, &mut dialog.note, message);
            }
            PluginsMsg::SaveSettings if !page.busy => {
                let Some(id) = page.selected_plugin().map(|plugin| plugin.id.clone()) else {
                    return Vec::new();
                };
                // Kept until the plugin took them: a refusal leaves what was typed (RC-080-44).
                let values = page.drafts.clone().into_iter().collect();
                page.busy = true;
                return call(PluginsCall::Settings { id, values });
            }
            PluginsMsg::Enable(..)
            | PluginsMsg::Rollback(_)
            | PluginsMsg::Resume(_)
            | PluginsMsg::SaveSettings => {}
            PluginsMsg::Answered(answer) => match *answer {
                PluginsAnswer::Listed(Ok((plugins, calls, sources, (versions, held)))) => {
                    page.sources = sources;
                    // A question with nothing left to remove closes.
                    page.old.asking &= !versions.is_empty();
                    page.old.versions = versions;
                    page.old.held = held;
                    page.selected = page
                        .selected
                        .take()
                        .filter(|id| plugins.iter().any(|plugin| plugin.id == *id));
                    page.calls = calls;
                    page.plugins = Some(plugins);
                    plugins_remove::relisted(page);
                }
                PluginsAnswer::Previewed(Ok(preview)) => {
                    page.busy = false;
                    page.preview = Some(preview);
                }
                PluginsAnswer::Changed(Ok(note)) => {
                    page.busy = false;
                    page.preview = None;
                    page.drafts.clear();
                    dialog.note = Some((note.to_owned(), false));
                    let selected = page.selected.clone();
                    return call(PluginsCall::List { selected });
                }
                PluginsAnswer::RemovedOld(Ok(note)) => {
                    page.busy = false;
                    dialog.note = Some((note, false));
                    let selected = page.selected.clone();
                    return call(PluginsCall::List { selected });
                }
                PluginsAnswer::Listed(Err(code))
                | PluginsAnswer::Previewed(Err(code))
                | PluginsAnswer::Changed(Err(code))
                | PluginsAnswer::RemovedOld(Err(code)) => {
                    page.busy = false;
                    dialog.note = Some((error_text(code), true));
                }
            },
        }
        Vec::new()
    }
}

#[cfg(test)]
#[path = "plugins_tests.rs"]
mod tests;
