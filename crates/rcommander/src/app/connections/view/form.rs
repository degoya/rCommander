//! The right side: the form of the connection at the cursor (or a new one), each field with its
//! error under it, or the master-password prompt while it is open. A secret field shows only
//! what is typed now - never a stored value - and only in clear while the vault is not locked.

use iced::{
    Alignment, Element, Length,
    widget::{Column, checkbox, column, container, row},
};
use rc_engine::{
    AuthMethod, ConnectionId, ConnectionKind, DefaultView, SecretKind, SshState, VaultStateKind,
};
use rc_vault::{ExposeSecret as _, SecretString};

pub(super) use super::form_labels::kind_label;
use super::form_labels::{auth_label, field_label, forget_label, view_label};
pub(super) use super::vault_prompt::{vault_fields, vault_prompt};

use super::{Actions, field, hint, label, wrap};
use crate::{
    app::{
        Message,
        browse::{self, PathField},
        connections::{
            ConnMsg, ConnectionManager, Focus,
            form::{
                Edit, Field, Form, chain_text, jump_choices, secret_field, theme_choices, totp_hint,
            },
        },
    },
    i18n::t,
    theme::{
        self, Tokens, focus,
        icon::Icon,
        layout::{self, Labeled},
    },
};

/// The width of the labels in front of the controls.
const LABEL_WIDTH: f32 = 150.0;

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
    if form.id().is_none() && !form.is_credential() {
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
    let saved = form.id().is_some() || form.credential_id().is_some();
    let title = match (form.is_credential(), saved) {
        (true, true) => t!("connections.credential_title"),
        (true, false) => t!("connections.new_credential_title"),
        (false, true) => t!("connections.edit_title"),
        (false, false) => t!("connections.new_title"),
    };
    let mut side = column![
        label(title).font(theme::UI_FONT_STRONG),
        // The form fits its window, the tree beside it scrolls (RC-120-23).
        crate::theme::form_area::form_area(
            rows.padding([0, 12]),
            crate::app::dialog_windows::form_report(
                crate::app::dialog_windows::DialogWindow::Connections
            ),
        ),
    ]
    .spacing(10);
    if form.kind == ConnectionKind::Ssh
        && let Some(id) = stored
    {
        side = side.push(session_line(manager, id, tokens));
        side = side.push(super::remote::ssh_actions(id));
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
    Actions {
        left: vec![layout::secondary_icon_button(
            Icon::Test,
            t!("connections.test"),
            stored.map(|id| wrap(ConnMsg::Test(id))),
        )],
        right: vec![layout::primary_icon_button(
            Icon::Save,
            t!("connections.save"),
            (!manager.busy).then(|| wrap(ConnMsg::Save)),
        )],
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
    let control: Element<'a, Message> = match shown {
        Field::Name => text(&form.name, shown, Edit::Name),
        Field::Host => text(&form.host, shown, Edit::Host),
        Field::Port => text(&form.port, shown, Edit::Port),
        Field::User => text(&form.user, shown, Edit::User),
        Field::KeyPath => row![
            text(&form.key_path, shown, Edit::KeyPath),
            browse::button(PathField::ConnectionKey, &form.key_path, true),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .into(),
        Field::StartDirectory => text(&form.start_directory, shown, Edit::StartDirectory),
        Field::Notes => text(&form.notes, shown, Edit::Notes),
        Field::Password => secret(
            form,
            SecretKind::Password,
            &form.password,
            form.stored.has_password,
        ),
        Field::Passphrase => secret(
            form,
            SecretKind::Passphrase,
            &form.passphrase,
            form.stored.has_passphrase,
        ),
        Field::TotpSeed => secret(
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
        Field::Jump => {
            let none = Labeled(None, t!("connections.jump_none").to_owned());
            let hosts = jump_choices(&manager.tree.tree, form.id())
                .into_iter()
                .map(|(id, name)| Labeled(Some(id), name));
            choice(
                std::iter::once(none).chain(hosts),
                form.jump,
                ConnMsg::Jump,
                shown,
            )
        }
        Field::ThemeLight => theme_choice(form, false, ConnMsg::ThemeLight, shown),
        Field::ThemeDark => theme_choice(form, true, ConnMsg::ThemeDark, shown),
        Field::ImportKey => switch(form.import_key, t!("connections.import_key"), shown),
        Field::ScriptPassword => switch(false, t!("connections.script_password_open"), shown),
        Field::RootFiles => switch(form.root.enabled, t!("connections.root_files"), shown),
        Field::RootServer => text(&form.root.server, shown, Edit::RootServer),
        Field::Favourite => switch(form.favourite, t!("connections.favourite"), shown),
        Field::Forget(kind) => switch(form.forget.contains(&kind), forget_label(kind), shown),
    };
    let marker = if current { "\u{25B8} " } else { "" };
    let for_script = shown == Field::Password && form.uses_script_password();
    let name = if for_script {
        t!("connections.field.script_password")
    } else {
        field_label(shown)
    };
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

fn indented(content: Element<'_, Message>) -> Element<'_, Message> {
    layout::indented(LABEL_WIDTH, content)
}

fn text<'a>(value: &str, shown: Field, edit: fn(String) -> Edit) -> Element<'a, Message> {
    // field-label: the form's label column beside it (`line`)
    field("", value)
        .id(shown.id())
        .on_input(move |typed| wrap(ConnMsg::Edit(edit(typed))))
        .on_submit(wrap(ConnMsg::Save))
        .into()
}

/// A secret field: what is typed now, hidden unless shown; its placeholder says whether one
/// is stored.
fn secret<'a>(
    form: &Form,
    kind: SecretKind,
    typed: &SecretString,
    stored: bool,
) -> Element<'a, Message> {
    let placeholder = if stored {
        t!("connections.secret_stored")
    } else {
        t!("connections.secret_none")
    };
    let id = secret_field(kind).id();
    // field-label: the form's label column beside it (`line`); the placeholder is a hint
    field(placeholder, typed.expose_secret())
        .id(id)
        .secure(!form.reveal)
        .on_input(move |value| wrap(ConnMsg::Secret(kind, SecretString::from(value))))
        .on_submit(wrap(ConnMsg::Save))
        .into()
}

/// The theme of the light or the `dark` mode (RC-100-51): Default, then each theme of the mode;
/// one the window no longer knows shows as Default, which saving then stores.
fn theme_choice<'a>(
    form: &Form,
    dark: bool,
    message: fn(Option<String>) -> ConnMsg,
    shown: Field,
) -> Element<'a, Message> {
    let themes = theme_choices(dark);
    let current = form
        .theme(dark)
        .filter(|id| themes.iter().any(|(known, _)| known.as_str() == *id))
        .map(str::to_owned);
    let default = Labeled(None, t!("connections.theme_default").to_owned());
    let options = themes.into_iter().map(|(id, name)| Labeled(Some(id), name));
    choice(
        std::iter::once(default).chain(options),
        current,
        message,
        shown,
    )
}

/// A choice of the form: a stop of the focus ring by the field's id; the arrows choose the option
/// before and after, as a closed combo box does (RC-080-53), and Space changes it through the
/// manager's keys (`keys.rs`).
fn choice<'a, T: Clone + PartialEq + 'static>(
    options: impl Iterator<Item = Labeled<T>>,
    current: T,
    message: fn(T) -> ConnMsg,
    shown: Field,
) -> Element<'a, Message> {
    let on_select = move |picked: T| wrap(message(picked));
    layout::choice(
        options.collect(),
        Some(&current),
        on_select,
        shown.id(),
        260,
    )
    .id(shown.id())
    .into()
}

/// A switch of the form: a stop of the focus ring by the field's id; Space toggles it.
fn switch<'a>(on: bool, title: &'static str, shown: Field) -> Element<'a, Message> {
    let check = checkbox(on)
        .label(title)
        .size(14)
        .text_size(theme::TEXT_SIZE)
        .on_toggle(move |_| wrap(ConnMsg::Toggle(shown)));
    focus::Stop::toggle(check, shown.id(), Some(wrap(ConnMsg::Toggle(shown))))
        .id(shown.id())
        .into()
}
