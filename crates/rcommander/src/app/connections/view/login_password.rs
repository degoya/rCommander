//! The question for a login script's missing password (`connections/login_password.rs`).

use iced::{Element, widget::column};
use rc_vault::{ExposeSecret as _, SecretString};

use super::{VAULT_FIELD, field, hint, label, wrap};
use crate::{
    app::{
        Message,
        connections::{
            ConnMsg,
            login_password::{LoginPassword, LoginPasswordMsg},
        },
    },
    i18n::t,
    theme::{self, Tokens, fit, icon::Icon, layout},
};

fn say(message: LoginPasswordMsg) -> Message {
    wrap(ConnMsg::LoginPassword(message))
}

/// The question with its title, in place of the form.
pub(super) fn pane<'a>(asked: &'a LoginPassword, tokens: &'static Tokens) -> Element<'a, Message> {
    column![
        label(t!("connections.login_password.title")).font(theme::UI_FONT_STRONG),
        fields(asked, tokens)
    ]
    .spacing(10)
    .into()
}

/// The question without its title: the small dialog's head carries it.
pub(super) fn fields<'a>(
    asked: &'a LoginPassword,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let help = t!(
        "connections.login_password.help",
        name = asked.name.as_str()
    );
    let mut body = column![
        hint(help, tokens),
        layout::captioned(
            t!("connections.field.script_password"),
            field(
                t!("connections.field.script_password"),
                "",
                asked.password.expose_secret()
            )
            .id(VAULT_FIELD)
            .secret()
            .on_input(|value| say(LoginPasswordMsg::Input(SecretString::from(value))))
            .on_submit(say(LoginPasswordMsg::Submit)),
        ),
        layout::check(
            t!("connections.login_password.store"),
            asked.store,
            true,
            |on| say(LoginPasswordMsg::Store(on)),
        ),
    ]
    .spacing(10)
    .max_width(460);
    if let Some(error) = &asked.error {
        body = body.push(fit::prose(error.as_str()).color(tokens.status.danger));
    }
    body.push(layout::button_row(
        Some(layout::primary_icon_button(
            Icon::Confirm,
            t!("connections.vault.ok"),
            Some(say(LoginPasswordMsg::Submit)),
        )),
        [layout::secondary_icon_button(
            Icon::Close,
            t!("connections.vault.cancel"),
            Some(say(LoginPasswordMsg::Cancel)),
        )],
        [],
    ))
    .into()
}
