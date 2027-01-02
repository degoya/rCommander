//! The manager's work for the engine, run off the window's thread (inline in the tests): one
//! command whose answer comes back tagged, a save of the form as one `connections.save`, or keys
//! taken into the vault after an import. Every step is a command of the registry; the manager
//! keeps no data of its own.

use rc_engine::{
    Command, ConnectionId, Engine, Outcome, RootFiles, SaveConnectionRequest, SecretParam,
};

use super::ConnMsg;
use crate::{app::trust, i18n::said::shown};

/// What an answer is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Then {
    /// `connections.list`: the tree.
    Tree,
    /// `drives.list` or `connections.set_favourite`: which connections the drive bar lists.
    Drives,
    /// `vault.status`.
    Vault,
    /// `login_scripts.list`: the scripts a connection can run.
    Scripts,
    /// A change of the tree: the cursor goes to the folder or connection it answers.
    Select,
    /// The name typed in the tree with this number (`tree_name.rs`).
    Named(u32),
    /// A change whose result the tree's events bring.
    Changed,
    /// `connections.connect` of this connection: the session's events bring the result; a
    /// locked vault's refusal runs it again after the unlock.
    Connect(ConnectionId),
    /// `vault.create` or `vault.unlock` from the master-password prompt.
    VaultOpened,
    /// The import's preview (a dry run), by the number of its read (`preview::Held`).
    Preview(u32),
    /// The import itself.
    Imported,
    /// `connections.test` of this connection: the note under the form says how it went.
    Tested(ConnectionId),
    /// `certificates.list`: the trusted FTPS certificates.
    Certificates,
    /// The preview of the import from Total Commander (a dry run), by the number of its read.
    TcPreview(u32),
    /// The import from Total Commander itself.
    TcImported,
    /// Its passwords taken into the vault.
    TcPasswords,
    /// The preview of the import from Remote Desktop Manager (a dry run), by the number of its
    /// read.
    RdmPreview(u32),
    /// The import from Remote Desktop Manager itself.
    RdmImported,
    /// `secrets.sources`: the secret sources, and the shown connection's references.
    Sources,
    /// `secrets.source_search`: the entries for the panel's search, by the number of the search.
    SourceFound(u32),
    /// `secrets.source_map` or `.source_unmap`: the connection's references now.
    SourceMapped,
    /// `secrets.checkout_reason`: whether a reason is held for the next checkout (RC-100-38).
    SourceReason,
    /// `credentials.save` of the form: the shared credential as saved (RC-050-12).
    CredentialSaved,
    /// `proxies.save` of the form: the proxy as saved (RC-130-76).
    ProxySaved,
    /// `settings.get` of `vault.shared_credentials`: whether credentials are offered.
    SharedSetting,
    /// `settings.get` of `connections.focus_list`: where the keyboard starts (RC-050-15).
    FocusSetting,
    /// `connections.duplicate` of this connection: the copy, renamed next; a locked vault's
    /// refusal runs it again after the unlock (RC-050-15).
    Duplicated(ConnectionId),
    /// `inventory.take_over`: the new addresses the person took over (RC-130-84).
    TakenOver,
    /// `connections.root_files` of the shown connection (RC-120-78).
    RootFiles(ConnectionId),
    /// `forwards.list` of the shown connection (RC-110-03).
    Forwards,
    /// `forwards.save`, `.start`, `.stop` or `.delete` from the panel.
    ForwardDone,
    /// `settings.get` of `ssh.forwards_lan`: whether other addresses than loopback are offered.
    ForwardsLan,
    /// `plugin_connections.list`: the connections of plugins and the plugins that have them
    /// (RC-130-09).
    PluginConnections,
    /// `plugin_connections.save` of the plugin connection's form with this number.
    PluginSaved(u32),
    /// `connections.key_setup` of this connection: the question (RC-130-82).
    KeySetup(ConnectionId),
    /// `connections.key_setup_answer`: how it ended.
    KeySetupAnswer,
}

/// A key file of an imported connection to take into the vault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyToTake {
    pub alias: String,
    pub id: ConnectionId,
    pub path: String,
    /// Typed for an encrypted key; `Debug` never shows it.
    pub passphrase: Option<SecretParam>,
}

/// One piece of work.
pub enum ConnJob {
    Run(Then, Box<Command>),
    /// The form, and its files as root when that changed (RC-120-78).
    Save(Box<SaveConnectionRequest>, Option<RootFiles>),
    TakeKeys(Vec<KeyToTake>),
    /// A command of the inventories page (RC-100-39), answered to the page.
    Inventory(Box<Command>),
    /// A command of the page of the secret sources' addresses (RC-130-11), answered to the page.
    SourceAccess(Box<Command>),
}

impl ConnJob {
    /// Runs the job; its answer for the manager.
    pub async fn run(self, engine: Engine) -> ConnMsg {
        match self {
            Self::Run(then, command) => {
                let result = engine.dispatch(*command).await;
                // A question for the person stopped it: a yes runs it again (RC-130-101).
                if let Err(error) = &result
                    && matches!(then, Then::Connect(_) | Then::Tested(_) | Then::KeySetup(_))
                    && let Some(question) = trust::asked(&engine, error)
                {
                    return ConnMsg::Stopped(then, question, shown(error));
                }
                ConnMsg::Answer(then, Box::new(result.map_err(|error| shown(&error))))
            }
            Self::Save(request, root) => ConnMsg::Saved(save(&engine, *request, root).await),
            Self::TakeKeys(keys) => {
                let mut taken = Vec::with_capacity(keys.len());
                for key in keys {
                    let command = Command::ImportKey(rc_engine::ImportKeyRequest {
                        connection_id: key.id,
                        path: key.path,
                        passphrase: key.passphrase,
                    });
                    let result = engine.dispatch(command).await;
                    taken.push((key.alias, result.map(|_| ()).map_err(|error| error.code())));
                }
                ConnMsg::KeysTaken(taken)
            }
            Self::Inventory(command) => {
                ConnMsg::Inventory(super::inventory::InventoryMsg::Answer(Box::new(
                    engine
                        .dispatch(*command)
                        .await
                        .map_err(|error| error.code()),
                )))
            }
            Self::SourceAccess(command) => {
                let answer = engine.dispatch(*command).await;
                ConnMsg::SourceAccess(super::source_access::SourceAccessMsg::Answer(Box::new(
                    answer.map_err(|error| shown(&error)),
                )))
            }
        }
    }
}

/// The whole form in one command: stored all of it, or refused with nothing stored. Its files as
/// root follow in a command of their own, which only a person's window may send.
async fn save(
    engine: &Engine,
    request: SaveConnectionRequest,
    root: Option<RootFiles>,
) -> Result<ConnectionId, &'static str> {
    let id = match engine.dispatch(Command::SaveConnection(request)).await {
        Ok(Outcome::Connection { connection }) => connection.id,
        Ok(_) => return Err("database_error"),
        Err(error) => return Err(error.code()),
    };
    if let Some(files) = root {
        engine
            .dispatch(Command::SetRootFiles { id, files })
            .await
            .map_err(|error| error.code())?;
    }
    Ok(id)
}

#[cfg(test)]
#[path = "jobs_tests.rs"]
mod tests;
