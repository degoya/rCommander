//! A proxy in the form (RC-130-76): its own form - name, type, address, user and password - and
//! the choice of one in an SSH connection's form. A connection has a jump host or a proxy, never
//! both: the way out belongs to the entry connected to first, so choosing one switches the other
//! off. The repository checks the same again when the form is saved.

use rc_engine::{
    Proxy, ProxyDraft, ProxyFields, ProxyId, ProxyKind, ProxyPatch, ProxySecret, SaveProxyRequest,
    SecretFlags, SecretKind, SecretParam,
};
use rc_vault::ExposeSecret as _;

use super::{Field, Form, Subject, plan::optional};

impl Form {
    /// An empty form for a new proxy.
    pub fn new_proxy() -> Self {
        let kind = ProxyKind::default();
        Self {
            subject: Subject::Proxy(None),
            port: kind.default_port().to_string(),
            proxy_kind: kind,
            favourite: false,
            original_favourite: false,
            ..Self::new(None)
        }
    }

    /// The form of a stored proxy.
    pub fn of_proxy(proxy: &Proxy) -> Self {
        Self {
            subject: Subject::Proxy(Some(Box::new(proxy.clone()))),
            name: proxy.name.clone(),
            proxy_kind: proxy.kind,
            host: proxy.host.clone(),
            port: proxy.port.to_string(),
            user: proxy.username.clone().unwrap_or_default(),
            stored: password_flag(proxy),
            ..Self::new_proxy()
        }
    }

    /// Whether it edits a proxy.
    pub fn is_proxy(&self) -> bool {
        matches!(self.subject, Subject::Proxy(_))
    }

    /// Whether it edits a connection: neither a shared credential nor a proxy.
    pub fn is_connection(&self) -> bool {
        matches!(self.subject, Subject::Connection)
    }

    /// The stored proxy it edits; `None` for a new one or anything else.
    pub fn proxy_id(&self) -> Option<ProxyId> {
        match &self.subject {
            Subject::Proxy(Some(proxy)) => Some(proxy.id),
            _ => None,
        }
    }

    /// Whether what it edits is stored already.
    pub fn is_stored(&self) -> bool {
        self.id().is_some() || self.credential_id().is_some() || self.proxy_id().is_some()
    }

    /// Whether the jump host cannot be chosen now: a proxy is.
    pub fn jump_blocked(&self) -> bool {
        self.proxy.is_some()
    }

    /// Whether the proxy cannot be chosen now: a jump host is.
    pub fn proxy_blocked(&self) -> bool {
        self.jump.is_some()
    }

    /// Another proxy for the connection; `None` goes out directly. Not beside a jump host.
    pub fn set_proxy(&mut self, proxy: Option<ProxyId>) {
        if self.proxy_blocked() {
            return;
        }
        self.proxy = proxy;
        self.touched(Field::Proxy);
    }

    /// Another kind of proxy; a port at the old one's default follows to the new one's.
    pub fn set_proxy_kind(&mut self, kind: ProxyKind) {
        let default = self.proxy_kind.default_port().to_string();
        if self.port.trim().is_empty() || self.port.trim() == default {
            self.port = kind.default_port().to_string();
        }
        self.proxy_kind = kind;
        self.touched(Field::ProxyKind);
    }

    /// The controls of a proxy's form, in Tab order.
    pub(super) fn proxy_fields(&self) -> Vec<Field> {
        let mut fields = vec![
            Field::Name,
            Field::ProxyKind,
            Field::Host,
            Field::Port,
            Field::User,
            Field::Password,
        ];
        if self.stored.has_password {
            fields.push(Field::Forget(SecretKind::Password));
        }
        fields
    }

    /// What saving a proxy's form sends, or the fields that cannot be saved as typed.
    pub fn proxy_plan(&self) -> Result<SaveProxyRequest, Vec<(Field, &'static str)>> {
        let mut invalid = Vec::new();
        let name = self.name.trim();
        if name.is_empty() {
            invalid.push((Field::Name, "name_empty"));
        }
        let port = self.checked_address(&mut invalid);
        let user = self.user.trim();
        let typed = self.password.expose_secret();
        if user.is_empty() && !typed.is_empty() {
            invalid.push((Field::User, "proxy_user_empty"));
        }
        if !invalid.is_empty() {
            return Err(invalid);
        }
        let host = self.host.trim();
        let fields = match &self.subject {
            Subject::Proxy(Some(original)) => {
                let port = port.unwrap_or_else(|| i64::from(self.proxy_kind.default_port()));
                ProxyFields::Update {
                    id: original.id,
                    patch: ProxyPatch {
                        name: (name != original.name).then(|| name.to_owned()),
                        kind: (self.proxy_kind != original.kind).then_some(self.proxy_kind),
                        host: (host != original.host).then(|| host.to_owned()),
                        port: (port != i64::from(original.port)).then_some(port),
                        username: (user != original.username.as_deref().unwrap_or_default())
                            .then(|| user.to_owned()),
                    },
                }
            }
            _ => ProxyFields::Create {
                proxy: ProxyDraft {
                    name: name.to_owned(),
                    kind: self.proxy_kind,
                    host: host.to_owned(),
                    port,
                    username: optional(user),
                },
            },
        };
        let forget = self.stored.has_password && self.forget.contains(&SecretKind::Password);
        let password = if !typed.is_empty() {
            Some(ProxySecret::Set {
                value: SecretParam::new(typed.to_owned()),
            })
        } else {
            forget.then_some(ProxySecret::Clear)
        };
        Ok(SaveProxyRequest { fields, password })
    }

    /// [`Form::rebase`] for a proxy's form.
    pub fn rebase_proxy(&mut self, proxy: &Proxy) {
        self.stored = password_flag(proxy);
        if !proxy.has_password {
            self.forget.clear();
        }
        self.subject = Subject::Proxy(Some(Box::new(proxy.clone())));
    }
}

/// The flags of a proxy's one secret.
fn password_flag(proxy: &Proxy) -> SecretFlags {
    SecretFlags {
        has_password: proxy.has_password,
        ..SecretFlags::default()
    }
}

#[cfg(test)]
#[path = "proxy_tests.rs"]
mod tests;
