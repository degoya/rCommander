//! The right side: the form of the connection at the cursor (or a new one), each field with its
//! error under it, or the master-password prompt while it is open. A secret field shows only
//! what is typed now - never a stored value - and only in clear while the vault is not locked.

use iced::{
    Alignment, Element, Length,
    widget::{Column, column, container, row},
};
use rc_engine::{
    AuthMethod, ConnectionId, ConnectionKind, DefaultView, SecretKind, SshState, VaultStateKind,
};

pub(super) use super::form_labels::kind_label;
use super::form_labels::{auth_label, field_label, forget_label, form_title, view_label};
pub(super) use super::vault_prompt::{vault_fields, vault_prompt};

use super::{
    Actions,
    form_controls::{
        choice, hinted, indented, jump_choice, proxy_choice, proxy_kind_choice, secret, switch,
        text, theme_choice,
    },
    hint, label, wrap,
};
use crate::{
    app::{
        Message,
        browse::{self, PathField},
        connections::{
            ConnMsg, ConnectionManager, Focus,
            form::{Edit, Field, Form, chain_text, totp_hint},
        },
    },
    i18n::t,
    theme::{
        self, Tokens,
        icon::Icon,
        layout::{self, Labeled},
    },
};

/// The width of the labels in front of the controls.
pub(super) const LABEL_WIDTH: f32 = 150.0;

pub(super) fn side<'a>(
    manager: &'a ConnectionManager,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    if let Some(prompt) = &manager.prompt {
        return vault_prompt(prompt, tokens);
    }
    if let Some(asked) = &manager.login_password {
        return super::login_password::pane(asked, tokens);
    }
    if let Some(shown) = &manager.key_setup {
        return super::key_setup::pane(shown, tokens);
    }
    if let Some(form) = &manager.plugin_form {
        return super::plugin_connection::side(manager, form, tokens);
    }
    let Some(form) = &manager.form else {
        if let Some(crate::app::connections::TreeItem::Folder(id)) = manager.tree.current() {
            return super::toolbar::folder_pane(manager, id, tokens);
        }
        return container(hint(t!("connections.choose"), tokens))
            .padding(8)
            .into();
    };
    let current = match manager.focus {
        Focus::Field(field) => Some(field),
        _ => None,
    };
    let locked = manager.vault == Some(VaultStateKind::Locked);
    let mut rows = Column::new().spacing(8);
    // What a new connection is, once a plugin has connections of its own (RC-130-09).
    if form.id().is_none() && form.is_connection() {
        rows = rows.extend(super::plugin_connection::kind_row(manager, None));
    }
    for shown in form.fields() {
        rows = rows.push(field_row(
            manager,
            form,
            shown,
            current == Some(shown),
            locked,
            tokens,
        ));
    }
    if form.uses_password() || form.uses_script_password() || form.uses_key() || form.uses_totp() {
        rows = rows.push(layout::check(
            t!("connections.reveal"),
            form.reveal,
            !locked,
            |on| wrap(ConnMsg::Reveal(on)),
        ));
    }
    // Where a stored connection's secrets come from (RC-100-34); not from a shared credential.
    if form.id().is_some()
        && form.shared.is_none()
        && let Some(panel) = super::sources::panel(manager, form, tokens)
    {
        rows = rows.push(panel);
    }
    // Its port forwards (RC-110-03).
    if let Some(panel) = super::forwards::panel(manager, tokens) {
        rows = rows.push(panel);
    }
    // A session: of the connection as stored, so not while the form has edits.
    let stored = form.id().filter(|_| !form.dirty);
    let mut side = column![
        label(form_title(form)).font(theme::UI_FONT_STRONG),
        // The form fits its window, the tree beside it scrolls (RC-120-23).
        crate::theme::form_area::form_area(
            rows.padding([0, 12]),
            crate::app::dialog_windows::form_report(
                crate::app::dialog_windows::DialogWindow::Connections
            ),
        ),
    ]
    .spacing(10);
    // A new address its inventory names (RC-130-84).
    if let Some(held) = stored.and_then(|id| manager.held_address(id)) {
        side = side.push(super::held::connection(held, tokens));
    }
    if form.kind == ConnectionKind::Ssh
        && let Some(id) = stored
    {
        side = side.push(session_line(manager, id, tokens));
        side = side.push(super::remote::ssh_actions(id));
        side = side.push(super::remote::key_setup_action(id, !manager.testing));
    }
    if matches!(
        form.kind,
        ConnectionKind::Ftps | ConnectionKind::FtpsImplicit
    ) && let Some(id) = stored
    {
        side = side.push(super::remote::certificates(manager, id, tokens));
    }
    side.into()
}

/// The form's Test (an extra action, at the left) and Save (the primary, beside Close), for the
/// card's row of buttons; none while no form shows or the master-password prompt stands in its
/// place.
pub(super) fn actions<'a>(manager: &ConnectionManager) -> Actions<'a> {
    if let Some(form) = manager.plugin_form.as_ref().filter(|_| !manager.asks()) {
        return super::plugin_connection::actions(manager, form);
    }
    let Some(form) = manager.form.as_ref().filter(|_| !manager.asks()) else {
        return Actions::default();
    };
    // A test: of the connection as stored, so not while the form has edits or a test runs.
    let stored = form.id().filter(|_| !form.dirty && !manager.testing);
    let save = layout::primary_icon_button(
        Icon::Save,
        t!("connections.save"),
        (!manager.busy).then(|| wrap(ConnMsg::Save)),
    );
    // Not for a shared credential or a proxy: there is nothing to open (RC-130-102).
    let open = form.is_connection().then(|| {
        layout::secondary_icon_button(
            Icon::Connect,
            t!("connections.save_open"),
            (!manager.busy).then(|| wrap(ConnMsg::SaveOpen)),
        )
    });
    Actions {
        left: vec![layout::secondary_icon_button(
            Icon::Test,
            t!("connections.test"),
            stored.map(|id| wrap(ConnMsg::Test(id))),
        )],
        right: std::iter::once(save).chain(open).collect(),
    }
}

/// The SSH session of the stored connection `id`: its state, and Connect or Disconnect.
fn session_line<'a>(
    manager: &'a ConnectionManager,
    id: ConnectionId,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let (state, action) = match manager.session(id) {
        None => (
            t!("connections.session.none").to_owned(),
            (
                Icon::Connect,
                t!("connections.connect"),
                ConnMsg::Connect(id),
            ),
        ),
        Some(status) if status.state == SshState::Connecting => (
            t!("connections.session.connecting").to_owned(),
            (
                Icon::Disconnect,
                t!("connections.disconnect"),
                ConnMsg::Disconnect(id),
            ),
        ),
        Some(status) => (
            t!("connections.session.connected", count = status.channels),
            (
                Icon::Disconnect,
                t!("connections.disconnect"),
                ConnMsg::Disconnect(id),
            ),
        ),
    };
    row![
        hint(state, tokens).width(Length::Fill),
        layout::secondary_icon_button(action.0, action.1, Some(wrap(action.2))),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

/// One field: its label (marked while the keyboard is on it), its control, its error.
fn field_row<'a>(
    manager: &'a ConnectionManager,
    form: &'a Form,
    shown: Field,
    current: bool,
    locked: bool,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let for_script = shown == Field::Password && form.uses_script_password();
    let name = if for_script {
        t!("connections.field.script_password")
    } else {
        field_label(shown)
    };
    let control: Element<'a, Message> = match shown {
        Field::Name => hinted(name, &form.suggested, &form.name, shown, Edit::Name),
        Field::Host => text(name, &form.host, shown, Edit::Host),
        Field::Port => text(name, &form.port, shown, Edit::Port),
        Field::User => text(name, &form.user, shown, Edit::User),
        Field::KeyPath => row![
            text(name, &form.key_path, shown, Edit::KeyPath),
            browse::button(PathField::ConnectionKey, &form.key_path, true),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .into(),
        Field::StartDirectory => text(name, &form.start_directory, shown, Edit::StartDirectory),
        Field::Notes => text(name, &form.notes, shown, Edit::Notes),
        Field::Password => secret(
            name,
            form,
            SecretKind::Password,
            &form.password,
            form.stored.has_password,
        ),
        Field::Passphrase => secret(
            name,
            form,
            SecretKind::Passphrase,
            &form.passphrase,
            form.stored.has_passphrase,
        ),
        Field::TotpSeed => secret(
            name,
            form,
            SecretKind::TotpSeed,
            &form.totp_seed,
            form.stored.has_totp_seed,
        ),
        Field::Credential => {
            let own = Labeled(None, t!("connections.credential_own").to_owned());
            let shared = manager
                .tree
                .credentials()
                .into_iter()
                .map(|entry| Labeled(Some(entry.id), entry.name.clone()));
            choice(
                std::iter::once(own).chain(shared),
                form.shared,
                ConnMsg::Shared,
                shown,
            )
        }
        Field::Kind => choice(
            ConnectionKind::ALL
                .iter()
                .map(|kind| Labeled(*kind, kind_label(*kind).to_owned())),
            form.kind,
            ConnMsg::Kind,
            shown,
        ),
        Field::Auth => choice(
            AuthMethod::ALL
                .iter()
                .map(|auth| Labeled(*auth, auth_label(*auth).to_owned())),
            form.auth,
            ConnMsg::Auth,
            shown,
        ),
        Field::View => choice(
            DefaultView::ALL
                .iter()
                .map(|view| Labeled(*view, view_label(*view).to_owned())),
            form.view,
            ConnMsg::View,
            shown,
        ),
        Field::Script => {
            let none = Labeled(None, t!("connections.script_none").to_owned());
            let scripts = manager
                .scripts
                .iter()
                .map(|(id, name)| Labeled(Some(*id), name.clone()));
            choice(
                std::iter::once(none).chain(scripts),
                form.script,
                ConnMsg::Script,
                shown,
            )
        }
        Field::Jump => jump_choice(manager, form, tokens),
        Field::Proxy => proxy_choice(manager, form, tokens),
        Field::ProxyKind => proxy_kind_choice(form),
        Field::ThemeLight => theme_choice(form, false, ConnMsg::ThemeLight, shown),
        Field::ThemeDark => theme_choice(form, true, ConnMsg::ThemeDark, shown),
        Field::ImportKey => switch(form.import_key, t!("connections.import_key"), shown),
        Field::ScriptPassword => switch(false, t!("connections.script_password_open"), shown),
        Field::RootFiles => switch(form.root.enabled, t!("connections.root_files"), shown),
        Field::RootServer => text(name, &form.root.server, shown, Edit::RootServer),
        Field::Favourite => switch(form.favourite, t!("connections.favourite"), shown),
        Field::More => switch(form.more, t!("connections.more"), shown),
        Field::Forget(kind) => switch(form.forget.contains(&kind), forget_label(kind), shown),
    };
    let marker = if current { "\u{25B8} " } else { "" };
    let mut column = column![layout::label_row(
        LABEL_WIDTH,
        label(format!("{marker}{name}")),
        container(control).width(Length::Fill),
    )]
    .spacing(2);
    if shown == Field::TotpSeed {
        column = column.push(indented(hint(totp_hint(), tokens).into()));
    }
    // The chain it goes through, the first hop first (RC-110-03).
    if shown == Field::Jump
        && let Some(chain) = chain_text(&manager.tree.tree, form.jump)
    {
        let via = t!("connections.jump_chain", chain = chain);
        column = column.push(indented(hint(via, tokens).into()));
    }
    let note = match shown {
        Field::Script if form.kind == ConnectionKind::Ssh => {
            Some(t!("connections.script_terminal_only"))
        }
        Field::RootFiles => Some(t!("connections.root_files_note")),
        Field::RootServer => Some(t!("connections.root_server_note")),
        _ => None,
    };
    if let Some(note) = note {
        column = column.push(indented(hint(note, tokens).into()));
    }
    if for_script {
        let note = t!("connections.script_password_note");
        column = column.push(indented(hint(note, tokens).into()));
    }
    // Both kinds of proxy take the login in clear (RC-130-76).
    if shown == Field::Password && form.is_proxy() {
        let note = t!("connections.proxy_password_note");
        column = column.push(indented(hint(note, tokens).into()));
    }
    if matches!(shown, Field::Password | Field::Passphrase | Field::TotpSeed) {
        let note = if locked {
            t!("connections.secret_locked")
        } else {
            t!("connections.secret_note")
        };
        column = column.push(indented(hint(note, tokens).into()));
    }
    if shown == Field::User
        && let Some(entry) = form.shared.and_then(|id| manager.tree.credential(id))
    {
        let user = entry.username.as_deref().unwrap_or_default();
        let note = t!("connections.credential_user", user = user);
        column = column.push(indented(hint(note, tokens).into()));
    }
    if shown == Field::KeyPath
        && let Some(key) = &form.stored_key
    {
        let stored = t!(
            "connections.key_stored",
            key_type = key.key_type,
            fingerprint = key.fingerprint
        );
        column = column.push(indented(hint(stored, tokens).into()));
        if let Some(certificate) = &key.certificate {
            let now = super::certificate::unix_now();
            for (line, warning) in super::certificate::lines(certificate, now) {
                let line = if warning {
                    label(line).size(12).color(tokens.status.danger)
                } else {
                    hint(line, tokens)
                };
                column = column.push(indented(line.into()));
            }
        }
    }
    if let Some(error) = form.error(shown) {
        column = column.push(indented(
            label(error).size(12).color(tokens.status.danger).into(),
        ));
    }
    column.into()
}
