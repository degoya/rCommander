//! The script's password beside a key or the agent (RC-120-76): when its field shows, that it is
//! sent as the connection's password, and what a save says is still missing.

use rc_engine::{AuthMethod, SecretChange, SecretFlags, SecretKind, SecretParam};
use rc_vault::SecretString;

use super::{Field, Form, ScriptNeeds};

const SENDS_PASSWORD: ScriptNeeds = ScriptNeeds {
    password: true,
    totp: false,
    lost: false,
};

fn form(auth: AuthMethod) -> Form {
    let mut form = Form::new(None);
    form.name = "web".into();
    form.host = "web.example.org".into();
    form.set_auth(auth);
    form
}

#[test]
fn a_key_or_agent_login_shows_the_password_once_the_script_sends_it() {
    for auth in [AuthMethod::Key, AuthMethod::Agent] {
        let mut form = form(auth);
        assert!(!form.uses_password(), "never the login's");
        assert!(!form.all_fields().contains(&Field::Password));
        assert!(form.all_fields().contains(&Field::ScriptPassword));
        form.needs = SENDS_PASSWORD;
        assert!(form.all_fields().contains(&Field::Password));
        assert!(!form.all_fields().contains(&Field::ScriptPassword));
    }
}

#[test]
fn the_switch_opens_the_field_and_changes_nothing() {
    let mut form = form(AuthMethod::Key);
    form.dirty = false;
    form.toggle(Field::ScriptPassword);
    assert!(form.all_fields().contains(&Field::Password));
    assert!(!form.dirty);
}

#[test]
fn a_password_login_has_its_one_field() {
    let mut form = form(AuthMethod::Password);
    form.needs = SENDS_PASSWORD;
    let fields = form.all_fields();
    let shown = fields
        .iter()
        .filter(|field| matches!(field, Field::Password | Field::ScriptPassword));
    assert_eq!(shown.count(), 1);
    assert!(!form.uses_script_password());
}

#[test]
fn the_password_and_the_passphrase_are_stored_each_as_itself() {
    let mut form = form(AuthMethod::Key);
    form.needs = SENDS_PASSWORD;
    form.secret(SecretKind::Password, SecretString::from("for sudo"));
    form.secret(SecretKind::Passphrase, SecretString::from("for the key"));
    let plan = form.plan().expect("a plan");
    let set = |kind, value: &str| SecretChange::Set {
        kind,
        value: SecretParam::from(value),
    };
    assert_eq!(
        plan.secrets,
        [
            set(SecretKind::Password, "for sudo"),
            set(SecretKind::Passphrase, "for the key"),
        ]
    );
}

#[test]
fn a_save_names_the_secret_the_script_misses() {
    let mut form = form(AuthMethod::Key);
    form.needs = SENDS_PASSWORD;
    assert!(form.needs.unmet(form.stored_after_save()).is_some());
    form.secret(SecretKind::Password, SecretString::from("for sudo"));
    assert_eq!(form.needs.unmet(form.stored_after_save()), None);
    let nothing = SecretFlags::default();
    let totp = ScriptNeeds {
        totp: true,
        ..ScriptNeeds::default()
    };
    let lost = ScriptNeeds {
        lost: true,
        ..ScriptNeeds::default()
    };
    assert!(totp.unmet(nothing).is_some());
    assert!(lost.unmet(nothing).is_some());
    assert_eq!(ScriptNeeds::default().unmet(nothing), None);
}
