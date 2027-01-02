//! The controls of the form: a text field, a secret, a choice, a switch, each with the field's id
//! as its stop of the focus ring. Out of `form.rs`, which was full.

use iced::Element;
use rc_engine::{ProxyKind, SecretKind};
use rc_vault::{ExposeSecret as _, SecretString};
use rcubes::input;

use super::{field, form::LABEL_WIDTH, form_labels::proxy_kind_label, hint, wrap};
use crate::{
    app::{
        Message,
        connections::{
            ConnMsg, ConnectionManager,
            form::{Edit, Field, Form, jump_choices, secret_field, theme_choices},
        },
    },
    i18n::t,
    theme::{
        self, Tokens, focus,
        layout::{self, Labeled},
    },
};

pub(super) fn indented(content: Element<'_, Message>) -> Element<'_, Message> {
    layout::indented(LABEL_WIDTH, content)
}

/// The text field of `shown`, named `label` as the form's label column names it.
pub(super) fn text<'a>(
    label: &str,
    value: &'a str,
    shown: Field,
    edit: fn(String) -> Edit,
) -> Element<'a, Message> {
    hinted(label, "", value, shown, edit)
}

/// [`text`] with `hint` in it while it is empty: what is taken then.
pub(super) fn hinted<'a>(
    label: &str,
    hint: &'a str,
    value: &'a str,
    shown: Field,
    edit: fn(String) -> Edit,
) -> Element<'a, Message> {
    // field-label: the form's label column beside it (`line`); the placeholder is a hint
    field(label, hint, value)
        .id(shown.id())
        .on_input(move |typed| wrap(ConnMsg::Edit(edit(typed))))
        .on_submit(wrap(ConnMsg::Save))
        .into()
}

/// A secret field: what is typed now, hidden unless shown; its placeholder says whether one
/// is stored.
pub(super) fn secret<'a>(
    label: &str,
    form: &Form,
    kind: SecretKind,
    typed: &'a SecretString,
    stored: bool,
) -> Element<'a, Message> {
    let placeholder = if stored {
        t!("connections.secret_stored")
    } else {
        t!("connections.secret_none")
    };
    let id = secret_field(kind).id();
    // field-label: the form's label column beside it (`line`); the placeholder is a hint
    let field = field(label, placeholder, typed.expose_secret())
        .id(id)
        .on_input(move |value| wrap(ConnMsg::Secret(kind, SecretString::from(value))))
        .on_submit(wrap(ConnMsg::Save));
    if form.reveal {
        field.into()
    } else {
        field.secret().into()
    }
}

/// The theme of the light or the `dark` mode (RC-100-51): Default, then each theme of the mode;
/// one the window no longer knows shows as Default, which saving then stores.
pub(super) fn theme_choice<'a>(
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
pub(super) fn choice<'a, T: Clone + PartialEq + 'static>(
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
pub(super) fn switch<'a>(on: bool, title: &'static str, shown: Field) -> Element<'a, Message> {
    let toggled = Some(wrap(ConnMsg::Toggle(shown)));
    let check = input::checkbox(title, on, toggled.clone()).look(theme::cubes::check());
    focus::Stop::toggle(check, shown.id(), toggled)
        .id(shown.id())
        .into()
}

/// The jump host (RC-110-03); while a proxy is chosen, the line why there is none to choose - a
/// connection has one or the other, and a disabled control is no stop.
pub(super) fn jump_choice<'a>(
    manager: &ConnectionManager,
    form: &Form,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    if form.jump_blocked() {
        return hint(t!("connections.jump_with_proxy"), tokens).into();
    }
    let none = Labeled(None, t!("connections.jump_none").to_owned());
    let hosts = jump_choices(&manager.tree.tree, form.id())
        .into_iter()
        .map(|(id, name)| Labeled(Some(id), name));
    choice(
        std::iter::once(none).chain(hosts),
        form.jump,
        ConnMsg::Jump,
        Field::Jump,
    )
}

/// The proxy (RC-130-76); while a jump host is chosen, the line where it is chosen instead.
pub(super) fn proxy_choice<'a>(
    manager: &ConnectionManager,
    form: &Form,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    if form.proxy_blocked() {
        return hint(t!("connections.proxy_with_jump"), tokens).into();
    }
    let none = Labeled(None, t!("connections.jump_none").to_owned());
    let proxies = &manager.tree.tree.proxies;
    let proxies = proxies
        .iter()
        .map(|proxy| Labeled(Some(proxy.id), proxy.name.clone()));
    choice(
        std::iter::once(none).chain(proxies),
        form.proxy,
        ConnMsg::Proxy,
        Field::Proxy,
    )
}

/// The kind of a proxy, in its own form.
pub(super) fn proxy_kind_choice<'a>(form: &Form) -> Element<'a, Message> {
    let kinds = ProxyKind::ALL
        .iter()
        .map(|kind| Labeled(*kind, proxy_kind_label(*kind).to_owned()));
    choice(kinds, form.proxy_kind, ConnMsg::ProxyKind, Field::ProxyKind)
}
