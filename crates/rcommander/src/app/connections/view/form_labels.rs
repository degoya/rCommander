//! The texts of the form: the labels of its fields and the names of its choices. Out of
//! `form.rs`, which was full.

use rc_engine::{AuthMethod, ConnectionKind, DefaultView, ProxyKind, SecretKind};

use crate::{
    app::connections::form::{Field, Form},
    i18n::t,
};

/// What the form edits, over its fields.
pub(super) fn form_title(form: &Form) -> &'static str {
    let saved = form.is_stored();
    if form.is_proxy() {
        if saved {
            t!("connections.proxy_title")
        } else {
            t!("connections.new_proxy_title")
        }
    } else {
        match (form.is_credential(), saved) {
            (true, true) => t!("connections.credential_title"),
            (true, false) => t!("connections.new_credential_title"),
            (false, true) => t!("connections.edit_title"),
            (false, false) => t!("connections.new_title"),
        }
    }
}

pub(super) fn field_label(shown: Field) -> &'static str {
    match shown {
        Field::Name => t!("connections.field.name"),
        Field::Kind => t!("connections.field.kind"),
        Field::Host => t!("connections.field.host"),
        Field::Port => t!("connections.field.port"),
        Field::User => t!("connections.field.user"),
        Field::Auth => t!("connections.field.auth"),
        Field::Credential => t!("connections.field.credential"),
        Field::Password => t!("connections.field.password"),
        Field::KeyPath => t!("connections.field.key_path"),
        Field::ImportKey
        | Field::Favourite
        | Field::ScriptPassword
        | Field::RootFiles
        | Field::More
        | Field::Forget(_) => "",
        Field::RootServer => t!("connections.field.root_server"),
        Field::Passphrase => t!("connections.field.passphrase"),
        Field::Script => t!("connections.field.script"),
        Field::View => t!("connections.field.view"),
        Field::StartDirectory => t!("connections.field.start_directory"),
        Field::Notes => t!("connections.field.notes"),
        Field::ThemeLight => t!("connections.field.theme_light"),
        Field::ThemeDark => t!("connections.field.theme_dark"),
        Field::TotpSeed => t!("connections.field.totp_seed"),
        Field::Jump => t!("connections.field.jump"),
        Field::Proxy => t!("connections.field.proxy"),
        Field::ProxyKind => t!("connections.field.proxy_kind"),
    }
}

pub(super) fn forget_label(kind: SecretKind) -> &'static str {
    match kind {
        SecretKind::Password => t!("connections.forget.password"),
        SecretKind::Key => t!("connections.forget.key"),
        SecretKind::Passphrase => t!("connections.forget.passphrase"),
        SecretKind::TotpSeed => t!("connections.forget.totp_seed"),
    }
}

/// A protocol's name; the FTP kinds of RC-070-01 by their stored name.
pub(in crate::app::connections) fn kind_label(kind: ConnectionKind) -> &'static str {
    match kind.as_str() {
        "ssh" => t!("connections.kind.ssh"),
        "ftp" => t!("connections.kind.ftp"),
        "ftps" => t!("connections.kind.ftps"),
        "ftps_implicit" => t!("connections.kind.ftps_implicit"),
        other => other,
    }
}

/// The name of a proxy's kind (RC-130-76).
pub(super) fn proxy_kind_label(kind: ProxyKind) -> &'static str {
    match kind {
        ProxyKind::Socks5 => t!("connections.proxy_kind.socks5"),
        ProxyKind::Http => t!("connections.proxy_kind.http"),
    }
}

pub(super) fn auth_label(auth: AuthMethod) -> &'static str {
    match auth.as_str() {
        "password" => t!("connections.auth.password"),
        "key" => t!("connections.auth.key"),
        "agent" => t!("connections.auth.agent"),
        "interactive" => t!("connections.auth.interactive"),
        "anonymous" => t!("connections.auth.anonymous"),
        other => other,
    }
}

pub(super) fn view_label(view: DefaultView) -> &'static str {
    match view.as_str() {
        "files" => t!("connections.view.files"),
        "terminal" => t!("connections.view.terminal"),
        other => other,
    }
}

#[cfg(test)]
#[path = "form_labels_tests.rs"]
mod tests;
