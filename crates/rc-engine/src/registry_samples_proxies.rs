//! The samples of the proxies' commands (RC-130-76).

use crate::{
    Command, ProxyDraft, ProxyFields, ProxyId, ProxyKind, ProxySecret, REDACTED, SaveProxyRequest,
    SecretParam,
};

/// One sample of each proxy command.
pub(super) fn proxies() -> Vec<Command> {
    vec![
        Command::SaveProxy(SaveProxyRequest {
            fields: ProxyFields::Create {
                proxy: ProxyDraft {
                    name: "office".into(),
                    kind: ProxyKind::Socks5,
                    host: "proxy.example.org".into(),
                    port: Some(1080),
                    username: Some("me".into()),
                },
            },
            password: Some(ProxySecret::Set {
                value: SecretParam::from(REDACTED),
            }),
        }),
        Command::DeleteProxy { id: ProxyId(1) },
    ]
}
