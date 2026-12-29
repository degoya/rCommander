//! The short form of a connection (RC-130-102): the server, the user, the sign-in and its secret
//! stand in front, everything else under "More details". A stored connection has in front whatever
//! it uses, so nothing it does is hidden. The name of a new one is suggested from its server.
//!
//! What a connection uses is what is stored, not what is being typed: a field never moves while
//! the form is edited.

use rc_engine::{AuthMethod, Connection, DefaultView, SecretKind};

use super::{Field, Form};

impl Form {
    /// The controls shown, in Tab order: those in front, the switch, and the others while it is on.
    pub fn fields(&self) -> Vec<Field> {
        let all = self.all_fields();
        if !self.is_connection() {
            return all;
        }
        let (mut fields, rest): (Vec<_>, Vec<_>) =
            all.into_iter().partition(|field| self.in_front(*field));
        if !rest.is_empty() {
            fields.push(Field::More);
            if self.more {
                fields.extend(rest);
            }
        }
        fields
    }

    /// Shows the other fields when one of them has an error.
    pub fn show_errors(&mut self) {
        let hidden = |field: &Field| self.is_connection() && !self.in_front(*field);
        self.more |= self.errors.iter().any(|(field, _)| hidden(field));
    }

    fn in_front(&self, field: Field) -> bool {
        match field {
            Field::Host
            | Field::User
            | Field::Auth
            | Field::KeyPath
            | Field::ImportKey
            | Field::Passphrase
            | Field::Forget(_) => true,
            // The login script's, or the sign-in's own.
            Field::Password if self.uses_script_password() => {
                self.stored.has_password || self.root.stored_on()
            }
            Field::Password => true,
            Field::RootFiles | Field::RootServer => self.root.stored_on(),
            _ => self
                .original
                .as_deref()
                .is_some_and(|stored| self.used(field, stored)),
        }
    }

    /// Whether the `stored` connection uses `field`: it differs from a new one's.
    fn used(&self, field: Field, stored: &Connection) -> bool {
        let text = |text: &Option<String>| text.as_deref().is_some_and(|text| !text.is_empty());
        match field {
            Field::Name | Field::Kind => true,
            Field::Port => stored.port != stored.kind.default_port(),
            Field::Jump => stored.jump_id.is_some(),
            Field::Proxy => stored.proxy_id.is_some(),
            Field::Credential => stored.credential_id.is_some(),
            // Keyboard-interactive is where a server asks for the code.
            Field::TotpSeed => {
                stored.secrets.has(SecretKind::TotpSeed)
                    || stored.auth_method == AuthMethod::Interactive
            }
            Field::Script | Field::ScriptPassword => stored.login_script_id.is_some(),
            Field::View => stored.default_view != DefaultView::default(),
            Field::StartDirectory => text(&stored.start_directory),
            Field::Notes => text(&stored.notes),
            Field::ThemeLight => stored.theme_light.is_some(),
            Field::ThemeDark => stored.theme_dark.is_some(),
            Field::Favourite => self.original_favourite,
            _ => false,
        }
    }

    /// The name a new connection gets when none is typed: its server, with a number where a
    /// connection beside it has that name; empty without a server.
    pub fn suggest_name<'a>(&mut self, taken: impl Iterator<Item = &'a str>) {
        let host = self.host.trim();
        if self.id().is_some() || !self.is_connection() || host.is_empty() {
            self.suggested.clear();
            return;
        }
        // Names are compared as the database compares them: ASCII case aside.
        let taken: Vec<String> = taken.map(str::to_ascii_lowercase).collect();
        let free = |name: &String| !taken.contains(&name.to_ascii_lowercase());
        self.suggested = std::iter::once(host.to_owned())
            .chain((2..).map(|number| format!("{host} ({number})")))
            .find(free)
            .unwrap_or_default();
    }

    /// The name as it is saved: what was typed, else the suggested one.
    pub(super) fn chosen_name(&self) -> &str {
        match self.name.trim() {
            "" if self.id().is_none() => &self.suggested,
            typed => typed,
        }
    }
}

#[cfg(test)]
#[path = "more_tests.rs"]
mod tests;
