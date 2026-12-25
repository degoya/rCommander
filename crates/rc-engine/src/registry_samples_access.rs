//! The samples of the commands for a secret source's address (RC-130-11) and for the new addresses
//! an inventory names (RC-130-84);
//! `registry_samples_more.rs` is full.

use crate::{
    Command, ConnectionId, REDACTED, SecretParam, SourceAccessRequest,
    inventory::{InventorySecret, SeenAddress},
};

pub(super) fn access() -> Vec<Command> {
    let source = "plugin:019d0000-0000-7000-8000-0000000000b1".to_owned();
    vec![
        Command::GetSourceAccess {
            source: source.clone(),
        },
        Command::DeleteSourceAccess {
            source: source.clone(),
        },
        Command::SaveSourceAccess(SourceAccessRequest {
            source: source.clone(),
            plugin_key: "k".into(),
            address: "https://vault.example.net/".into(),
            approved: true,
            secrets: vec![InventorySecret {
                slot: "token".into(),
                value: SecretParam::from(REDACTED),
            }],
        }),
        Command::TestSecretSource { source },
        Command::TakeOverAddresses {
            addresses: vec![SeenAddress {
                connection: ConnectionId(1),
                host: "web-01.example.net".into(),
                port: 22,
            }],
        },
    ]
}
