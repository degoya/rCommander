//! The samples of the plugin commands after `registry_samples_more.rs` was full (RC-110-55).

use crate::{
    Command, PluginConnectionId, PluginConnectionRequest, PluginVersionRef, REDACTED, SecretParam,
    inventory::InventorySecret,
};

/// One sample of each later plugin command.
pub(super) fn plugins() -> Vec<Command> {
    vec![
        Command::AnswerPluginQuestion {
            question: 1,
            answer: crate::plugins::PluginAnswer::Choice(2),
        },
        Command::RemoveOldPlugins {
            versions: Some(vec![PluginVersionRef {
                id: "p".into(),
                version: "1.0.0".into(),
            }]),
        },
        Command::RevokePluginDigest {
            id: "p".into(),
            version: "1.0.0".into(),
            reason: Some("withdrawn by its author".into()),
        },
        Command::RevokePluginKey {
            fingerprint: "SHA256:abc".into(),
        },
        Command::ListPluginConnections {},
        Command::SavePluginConnection(PluginConnectionRequest {
            id: Some(PluginConnectionId(1)),
            folder: None,
            plugin: "p".into(),
            plugin_key: "k".into(),
            name: "Backups".into(),
            address: "https://storage.example.net/".into(),
            fields: [("region".into(), "eu-1".into())].into(),
            approve: true,
            secrets: vec![InventorySecret {
                slot: "access_key".into(),
                value: SecretParam::from(REDACTED),
            }],
            clear: vec!["session_token".into()],
        }),
        Command::DeletePluginConnection {
            connection: PluginConnectionId(1),
        },
    ]
}
