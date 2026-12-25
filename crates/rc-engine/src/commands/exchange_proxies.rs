//! The proxies of an export and its import (RC-130-76). A connection's proxy travels by name, as
//! a login script does; an import compares the file's proxies with those here by that name
//! before the connections that go through them.
//!
//! A proxy here with another address, kind or user waits for the person's tick
//! (`proxy_changed`): every connection on it would go out another way, its stored password with
//! it. When the kind, host or port changes and the file brings no password, the stored one is
//! removed (`proxy_password_dropped`): it belongs to the server it was typed for, and the next
//! connect ends with `proxy_password_missing`. A connection whose proxy is neither here nor comes with the file is refused
//! (`proxy_not_found`) and never imported as a direct one; a file that names none leaves the
//! proxy a connection has here.

use std::collections::{HashMap, HashSet};

use rc_db::{
    Db,
    connections::{Proxy, ProxyPassword, ProxySave, ProxyTarget},
};
use rc_vault::ExposeSecret as _;

use super::{
    exchange_connections::folded,
    exchange_import::{choose, written},
    exchange_import_rows::{refused, row},
};
use crate::{
    Connection, ConnectionId, ConnectionKind, Engine, EngineError, ProxyDraft, ProxyFields,
    ProxyId, ProxyPatch, ProxySecret, SaveProxyRequest, SecretParam,
    exchange::{
        ConnectionsPart, ExchangePart, ExchangeRow, ExportSecret, ExportedConnection,
        ExportedProxy, RowStatus,
    },
};

/// What a proxy's name in the file stands for here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Named {
    /// The entry names none.
    None,
    Here(ProxyId),
    /// Not here yet: this import would add it.
    Coming,
    /// Not here, and left out by the ticks a preview was asked with.
    Unticked,
    Missing,
}

impl Named {
    pub(super) fn id(self) -> Option<ProxyId> {
        match self {
            Self::Here(id) => Some(id),
            _ => None,
        }
    }

    /// Whether `connection` would go out another way than now.
    pub(super) fn moves(self, connection: &Connection) -> bool {
        match self {
            Self::Here(id) => connection.proxy_id != Some(id),
            Self::Coming | Self::Unticked => true,
            Self::None | Self::Missing => false,
        }
    }
}

/// The proxies an import's connections can go through, by name (folded).
#[derive(Default)]
pub(super) struct Proxies(HashMap<String, Named>);

impl Proxies {
    pub(super) fn named(&self, entry: &ExportedConnection) -> Named {
        entry.proxy.as_deref().map_or(Named::None, |name| {
            self.0.get(&folded(name)).copied().unwrap_or(Named::Missing)
        })
    }
}

/// Why `entry` does not come in because of its proxy, as an error code.
pub(super) fn refusal(entry: &ExportedConnection, named: Named) -> Option<&'static str> {
    match named {
        Named::None => None,
        Named::Missing => Some("proxy_not_found"),
        _ if entry.connection.kind != ConnectionKind::Ssh => Some("proxy_needs_ssh"),
        _ if entry.jump.is_some() => Some("proxy_with_jump"),
        _ => None,
    }
}

/// A server as a row shows it, and the proxy in front of it.
pub(super) fn through(server: String, proxy: Option<&str>) -> String {
    match proxy {
        Some(proxy) => format!("{server} via proxy {}", proxy.trim()),
        None => server,
    }
}

/// `kind user@host:port`, as a row shows a proxy.
fn shown(proxy: &ProxyDraft) -> String {
    let port = proxy.port.unwrap_or(i64::from(proxy.kind.default_port()));
    let host = proxy.host.trim();
    match proxy.username.as_deref().map(str::trim) {
        Some(user) if !user.is_empty() => format!("{} {user}@{host}:{port}", proxy.kind.as_str()),
        _ => format!("{} {host}:{port}", proxy.kind.as_str()),
    }
}

fn draft_of(proxy: &Proxy) -> ProxyDraft {
    ProxyDraft {
        name: proxy.name.clone(),
        kind: proxy.kind,
        host: proxy.host.clone(),
        port: Some(i64::from(proxy.port)),
        username: proxy.username.clone(),
    }
}

/// The change that gives a stored proxy the values of `draft`.
fn patch_of(draft: &ProxyDraft) -> ProxyPatch {
    ProxyPatch {
        name: Some(draft.name.clone()),
        kind: Some(draft.kind),
        host: Some(draft.host.clone()),
        port: Some(draft.port.unwrap_or(i64::from(draft.kind.default_port()))),
        username: Some(draft.username.clone().unwrap_or_default()),
    }
}

/// What the import does to the password of the proxy `there`: the file's, or none for a proxy that
/// is another server then; `None` keeps the stored one.
fn password_change(entry: &ExportedProxy, there: Option<&Proxy>) -> Option<ProxySecret> {
    if let Some(value) = &entry.password {
        return Some(ProxySecret::Set {
            value: SecretParam::from(value.expose()),
        });
    }
    let there = there.filter(|there| there.has_password)?;
    let server = ProxyPatch {
        name: None,
        username: None,
        ..patch_of(&entry.proxy)
    };
    server.moves(there).then_some(ProxySecret::Clear)
}

impl Engine {
    /// Every proxy for an export, with its password when `secrets` go with it; the vault is
    /// open then.
    pub(super) async fn export_proxies(
        &self,
        proxies: &[Proxy],
        secrets: bool,
    ) -> Result<Vec<ExportedProxy>, EngineError> {
        let mut exported = Vec::with_capacity(proxies.len());
        for proxy in proxies {
            if !secrets {
                exported.push(ExportedProxy {
                    proxy: draft_of(proxy),
                    password: None,
                });
                continue;
            }
            // The address with its own password, whatever is saved meanwhile.
            let (stored, cipher) = self.db()?.proxy_with_password(proxy.id).await?;
            let password = match cipher {
                // No connection waits for it: nothing is announced for a vault locked meanwhile.
                Some(cipher) => {
                    let value = self
                        .proxy_password(proxy.id, &cipher, ConnectionId(0), false)
                        .await?;
                    Some(ExportSecret::new(value.expose_secret()))
                }
                None => None,
            };
            exported.push(ExportedProxy {
                proxy: ProxyDraft {
                    // The connections name it as the tree has it.
                    name: proxy.name.clone(),
                    ..draft_of(&stored)
                },
                password,
            });
        }
        Ok(exported)
    }

    /// The file's proxies against those here, and what a connection's proxy name stands for.
    pub(super) async fn exchange_proxies(
        &self,
        db: &Db,
        part: &ConnectionsPart,
        only: Option<&[String]>,
        dry_run: bool,
    ) -> Result<(Vec<ExchangeRow>, Proxies), EngineError> {
        let here = db.proxies().await?;
        let mut names: HashMap<String, Named> = here
            .iter()
            .map(|proxy| (folded(&proxy.name), Named::Here(proxy.id)))
            .collect();
        let mut seen = HashSet::new();
        let mut rows = Vec::with_capacity(part.proxies.len());
        for entry in &part.proxies {
            let name = folded(&entry.proxy.name);
            let mut row = row(
                format!("proxy:{name}"),
                ExchangePart::Connections,
                entry.proxy.name.trim().to_owned(),
            );
            row.new = Some(shown(&entry.proxy));
            row.secrets = entry.password.is_some();
            if name.is_empty() || !seen.insert(name.clone()) {
                row.status = refused("exchange_file_invalid");
                rows.push(row);
                continue;
            }
            let there = here.iter().find(|proxy| folded(&proxy.name) == name);
            let patch = patch_of(&entry.proxy);
            let save = ProxySave {
                target: match there {
                    Some(there) => ProxyTarget::Update {
                        id: there.id,
                        patch: &patch,
                    },
                    None => ProxyTarget::Create(&entry.proxy),
                },
                password: match password_change(entry, there) {
                    None => ProxyPassword::Keep,
                    Some(ProxySecret::Clear) => ProxyPassword::Clear,
                    Some(ProxySecret::Set { .. }) => ProxyPassword::Seal,
                },
            };
            if let Err(error) = db.check_proxy_save(&save).await {
                row.status = refused(error.code());
                rows.push(row);
                continue;
            }
            row.status = match there {
                None => RowStatus::New,
                Some(there) if patch.moves(there) => {
                    row.old = Some(shown(&draft_of(there)));
                    if save.password == ProxyPassword::Clear {
                        row.warning = Some("proxy_password_dropped".to_owned());
                    } else if there.has_password || there.connections > 0 {
                        row.warning = Some("proxy_changed".to_owned());
                    }
                    RowStatus::Changed
                }
                Some(there) if there.name != entry.proxy.name.trim() => RowStatus::Changed,
                Some(_) => RowStatus::Exists,
            };
            choose(&mut row, only);
            if dry_run {
                names.entry(name).or_insert(if row.selected {
                    Named::Coming
                } else {
                    Named::Unticked
                });
            } else if row.selected {
                let done = if there.is_some() {
                    RowStatus::Updated
                } else {
                    RowStatus::Created
                };
                row.status = match self.write_proxy(entry, there, patch).await {
                    Err(error @ (EngineError::VaultLocked | EngineError::Vault(_))) => {
                        return Err(error);
                    }
                    Ok(id) => {
                        names.insert(name, Named::Here(id));
                        done
                    }
                    Err(error) => written(Err(error), done),
                };
            }
            rows.push(row);
        }
        Ok((rows, Proxies(names)))
    }

    /// Writes one chosen proxy as the window's form would.
    async fn write_proxy(
        &self,
        entry: &ExportedProxy,
        there: Option<&Proxy>,
        patch: ProxyPatch,
    ) -> Result<ProxyId, EngineError> {
        let request = SaveProxyRequest {
            fields: match there {
                Some(there) => ProxyFields::Update {
                    id: there.id,
                    patch,
                },
                None => ProxyFields::Create {
                    proxy: entry.proxy.clone(),
                },
            },
            password: password_change(entry, there),
        };
        match self.save_proxy(&request).await? {
            crate::Outcome::Proxy { proxy } => Ok(proxy.id),
            _ => Err(EngineError::DatabaseUnavailable),
        }
    }
}

#[cfg(test)]
#[path = "exchange_proxies_tests.rs"]
mod tests;
