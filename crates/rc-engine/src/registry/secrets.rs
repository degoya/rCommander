//! Stored secrets of the connections (RC-050-03), the sources a secret can be taken from instead
//! of the vault (RC-100-34), and the reason a PAM system lends one for (RC-100-38).

use serde::{Deserialize, Serialize};

use super::{CommandClass, CommandSpec};
use crate::{ConnectionId, SecretParam};

/// The parameters of `secrets.import_key`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportKeyRequest {
    pub connection_id: ConnectionId,
    /// The private key file; its content is stored, the file is left as it is.
    pub path: String,
    /// Needed for an encrypted key (`key_passphrase_needed`, `key_passphrase_wrong`).
    #[serde(default)]
    pub passphrase: Option<SecretParam>,
}

/// The parameters of `secrets.provide_password`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProvidePasswordRequest {
    pub connection_id: ConnectionId,
    pub password: SecretParam,
    /// Keep it in the vault; else it serves the connection's next shell only.
    #[serde(default)]
    pub store: bool,
}

/// This group's rows, sorted by id.
pub(super) const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "secrets.checkout_reason",
        class: CommandClass::GuiOnly,
        summary: "The reason a PAM system is given when the connection's next login checks out its secret",
    },
    CommandSpec {
        id: "secrets.import_key",
        class: CommandClass::GuiOnly,
        summary: "Take a private key file (OpenSSH, PEM, PKCS#8, PuTTY ppk) and its passphrase into the vault",
    },
    CommandSpec {
        id: "secrets.provide_password",
        class: CommandClass::GuiOnly,
        summary: "The connection's password its login script needs, for the next shell or stored in the vault",
    },
    CommandSpec {
        id: "secrets.source_access",
        class: CommandClass::GuiOnly,
        summary: "The address entered for a secret source, whether it is approved and which fields hold a value",
    },
    CommandSpec {
        id: "secrets.source_access_delete",
        class: CommandClass::GuiOnly,
        summary: "Remove a secret source's address with its approval and the values stored for it",
    },
    CommandSpec {
        id: "secrets.source_access_save",
        class: CommandClass::GuiOnly,
        summary: "Enter the address of a secret source, approve it and store the values it is opened with",
    },
    CommandSpec {
        id: "secrets.source_map",
        class: CommandClass::GuiOnly,
        summary: "Take a connection's password, key, passphrase or one-time code from an entry of a secret source instead of the vault",
    },
    CommandSpec {
        id: "secrets.source_search",
        class: CommandClass::Read,
        summary: "Search a secret source: entry ids, titles, users and addresses, never a value",
    },
    CommandSpec {
        id: "secrets.source_test",
        class: CommandClass::GuiOnly,
        summary: "Ask a secret source at its address whether it answers",
    },
    CommandSpec {
        id: "secrets.source_unmap",
        class: CommandClass::GuiOnly,
        summary: "Take a connection's secret from the vault again instead of a secret source",
    },
    CommandSpec {
        id: "secrets.sources",
        class: CommandClass::Read,
        summary: "The installed secret sources and whether each answers; with a connection, its references",
    },
];

/// This group's [`super::Command`] variants, each after its id: `command.rs` gathers the
/// groups' lists into the enum, its serde names and [`super::Command::id`].
macro_rules! commands {
    ($next:ident, $rest:tt, { $($done:tt)* }) => {
        $next! { $rest, { $($done)*
            /// Asked for by [`crate::EngineEvent::CheckoutReasonNeeded`]; an empty reason
            /// forgets the one held (RC-100-38).
            "secrets.checkout_reason" => SetCheckoutReason {
                connection_id: ConnectionId,
                reason: String,
            },
            "secrets.import_key" => ImportKey(ImportKeyRequest),
            /// The answer to `login_password_needed` (RC-120-76).
            "secrets.provide_password" => ProvidePassword(ProvidePasswordRequest),
            /// A source at an address the person entered (RC-130-11).
            "secrets.source_access" => GetSourceAccess {
                source: String,
            },
            "secrets.source_access_delete" => DeleteSourceAccess {
                source: String,
            },
            "secrets.source_access_save" => SaveSourceAccess(SourceAccessRequest),
            "secrets.source_map" => MapSecretSource(SecretSourceRef),
            "secrets.source_search" => SearchSecretSource {
                /// `plugin:<id>`, as `secrets.sources` names it.
                source: String,
                query: String,
            },
            "secrets.source_test" => TestSecretSource {
                source: String,
            },
            "secrets.source_unmap" => UnmapSecretSource {
                connection_id: ConnectionId,
                kind: SecretKind,
            },
            "secrets.sources" => ListSecretSources {
                /// This connection's references too.
                #[serde(default)]
                connection_id: Option<ConnectionId>,
            },
        } }
    };
}
pub(super) use commands;

#[cfg(test)]
#[path = "secrets_tests.rs"]
mod tests;
