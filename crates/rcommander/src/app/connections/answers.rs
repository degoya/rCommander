//! What the engine answers the manager's commands (`jobs.rs`, [`Then`]), taken into its state.

use rc_engine::{ConnectionId, DriveGroup, Outcome};

use super::{ConnectionManager, TreeItem, form, jobs::Then};
use crate::{app::Effect, i18n::error_text};

impl ConnectionManager {
    /// The engine answered a command.
    pub(super) fn answer(
        &mut self,
        then: Then,
        result: Result<Outcome, &'static str>,
    ) -> Vec<Effect> {
        match (then, result) {
            (Then::Tree, Ok(Outcome::ConnectionTree { tree })) => {
                self.tree.tree = tree;
                self.refresh_form();
                return self.place_start();
            }
            (Then::FocusSetting, result) => return self.focus_setting(result),
            (Then::Duplicated(id), result) => return self.duplicated(id, result),
            (Then::Drives, Ok(Outcome::Drives { drives })) => {
                self.favourites = drives
                    .iter()
                    .filter(|drive| drive.group == DriveGroup::Servers && drive.favourite)
                    .filter_map(|drive| drive.id.strip_prefix("server:")?.parse().ok())
                    .map(ConnectionId)
                    .collect();
                self.refresh_form();
            }
            (Then::Vault, Ok(Outcome::Vault(status))) => self.vault = Some(status.state),
            (Then::Scripts, Ok(Outcome::LoginScripts { scripts })) => {
                self.script_needs = scripts
                    .iter()
                    .map(|script| (script.id.0, form::ScriptNeeds::of(script)))
                    .collect();
                self.scripts = scripts
                    .into_iter()
                    .map(|script| (script.id.0, script.name))
                    .collect();
            }
            // A list of scripts that cannot be read leaves only "none" to choose.
            (Then::Scripts, Err(_)) => self.scripts.clear(),
            (Then::Select, Ok(Outcome::Connection { connection })) => {
                self.tree.cursor = Some(TreeItem::Connection(connection.id));
                self.refresh_form();
            }
            (Then::Select, Ok(Outcome::Folder { folder })) => {
                self.tree.cursor = Some(TreeItem::Folder(folder.id));
                self.refresh_form();
            }
            (Then::Named(number), result) => return self.named(number, result),
            (Then::ProxySaved, result) => return self.proxy_saved(result),
            (Then::Select, Ok(Outcome::Proxy { proxy })) => {
                self.tree.cursor = Some(TreeItem::Proxy(proxy.id));
                self.refresh_form();
            }
            (Then::Select | Then::CredentialSaved | Then::SharedSetting, result) => {
                return self.credential_answer(then, result);
            }
            (Then::VaultOpened, result) => return self.vault_opened(result),
            (Then::Preview(_) | Then::Imported, result) => return self.import_answer(then, result),
            (Then::Connect(id) | Then::Tested(id), Err("vault_locked")) => {
                return self.session_refused(then, id);
            }
            (Then::Tested(_), result) => self.tested(result),
            (Then::Certificates, Ok(Outcome::TrustedCertificates { certificates })) => {
                self.certificates = certificates;
            }
            (Then::TcPreview(_) | Then::TcImported | Then::TcPasswords, result) => {
                return self.tc_import_answer(then, result);
            }
            (Then::RdmPreview(_) | Then::RdmImported, result) => {
                return self.rdm_import_answer(then, result);
            }
            (
                Then::Sources | Then::SourceFound(_) | Then::SourceMapped | Then::SourceReason,
                result,
            ) => {
                return self.source_answer(then, result);
            }
            (Then::TakenOver, result) => return self.addresses_taken_over(result),
            (Then::RootFiles(id), result) => return self.root_answer(id, result),
            (Then::Forwards | Then::ForwardDone | Then::ForwardsLan, result) => {
                return self.forward_answer(then, result);
            }
            (Then::PluginConnections, result) => return self.plugin_connections_listed(result),
            (Then::PluginSaved(number), result) => {
                return self.plugin_connection_saved(number, result);
            }
            (Then::KeySetup(_) | Then::KeySetupAnswer, result) => {
                return self.key_setup_answered(then, result);
            }
            (_, Err(code)) => self.note = Some((error_text(code), true)),
            // Every other answer is announced as an event too.
            (_, Ok(_)) => {}
        }
        Vec::new()
    }
}
