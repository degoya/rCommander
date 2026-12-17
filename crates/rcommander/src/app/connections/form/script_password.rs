//! The password a connection keeps for its login script's `sudo` while it logs in with a key or
//! the agent (RC-120-76). It never takes part in the login, and the key's passphrase is never
//! sent in its place. The field shows when the chosen script sends the connection's password, the
//! files are shown as root (RC-120-78) or one is stored; else a switch opens it.

use rc_engine::{AuthMethod, ConnectionKind, LoginScriptInfo, ScriptSecretRef, SecretFlags, Step};
use rc_vault::ExposeSecret as _;

use super::{Field, Form};
use crate::i18n::t;

/// The secrets a login script sends.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScriptNeeds {
    /// The connection's password.
    pub password: bool,
    /// A one-time code of the connection's seed.
    pub totp: bool,
    /// A secret of its own that is not stored with it.
    pub lost: bool,
}

impl ScriptNeeds {
    pub fn of(script: &LoginScriptInfo) -> Self {
        let mut needs = Self::default();
        for step in &script.steps {
            match step {
                Step::SendSecret {
                    source: ScriptSecretRef::ConnectionPassword,
                    ..
                } => needs.password = true,
                Step::SendSecret {
                    source: ScriptSecretRef::Stored { id },
                    ..
                } => needs.lost |= !script.secrets.iter().any(|secret| secret.id == *id),
                Step::SendTotp { .. } => needs.totp = true,
                _ => {}
            }
        }
        needs
    }

    /// Why the script will stop on a connection that keeps `stored`, for the note after a save.
    pub fn unmet(self, stored: SecretFlags) -> Option<&'static str> {
        if self.password && !stored.has_password {
            Some(t!("connections.saved_no_password"))
        } else if self.totp && !stored.has_totp_seed {
            Some(t!("connections.saved_no_totp"))
        } else if self.lost {
            Some(t!("connections.saved_no_script_secret"))
        } else {
            None
        }
    }
}

impl Form {
    /// Whether it can keep a password for the login script beside a key or the agent.
    fn offers_script_password(&self) -> bool {
        !self.is_credential()
            && self.shared.is_none()
            && self.kind == ConnectionKind::Ssh
            && matches!(self.auth, AuthMethod::Key | AuthMethod::Agent)
    }

    /// Whether the password field shows as the script's.
    pub fn uses_script_password(&self) -> bool {
        self.offers_script_password()
            && (self.needs.password
                || self.root.enabled
                || self.stored.has_password
                || self.script_password_open
                || !self.password.expose_secret().is_empty())
    }

    /// The field, or the switch that opens it, under the login script.
    pub(super) fn script_password_field(&self) -> Option<Field> {
        self.offers_script_password().then(|| {
            if self.uses_script_password() {
                Field::Password
            } else {
                Field::ScriptPassword
            }
        })
    }

    /// The secrets stored once the form as it stands is saved.
    pub fn stored_after_save(&self) -> SecretFlags {
        use rc_engine::SecretKind::{Password, TotpSeed};
        let after = |kind, typed: &rc_vault::SecretString, used: bool| {
            (self.stored.has(kind) && !self.forget.contains(&kind))
                || (used && !typed.expose_secret().is_empty())
        };
        SecretFlags {
            has_password: after(
                Password,
                &self.password,
                self.uses_password() || self.uses_script_password(),
            ),
            has_totp_seed: after(TotpSeed, &self.totp_seed, self.uses_totp()),
            ..self.stored
        }
    }
}

#[cfg(test)]
#[path = "script_password_tests.rs"]
mod tests;
