use rc_engine::{AuthMethod, Connection, ConnectionId, ConnectionKind, RootFiles, SecretKind};
use serde_json::json;

use super::super::{Edit, Field, Form};

/// A stored connection with nothing but what every one has, `extra` on top.
fn stored(extra: serde_json::Value) -> Connection {
    let mut value = json!({
        "id": 7, "folder_id": 2, "name": "web", "kind": "ssh", "host": "example.org", "port": 22,
        "username": "deploy", "auth_method": "password", "key_path": null,
        "login_script_id": null, "default_view": "files", "start_directory": null,
        "notes": null, "sort_order": 0, "created_at": "", "updated_at": "",
        "has_password": false, "has_key": false, "has_passphrase": false, "key": null
    });
    let extra = extra.as_object().expect("an object").clone();
    value.as_object_mut().expect("an object").extend(extra);
    serde_json::from_value(value).expect("a connection")
}

/// A new connection asks for the server, the user and the sign-in; the switch shows the rest
/// under them, and no field is lost.
#[test]
fn a_new_form_is_short_and_the_switch_shows_the_rest() {
    let mut form = Form::new(None);
    let short = [
        Field::Host,
        Field::User,
        Field::Auth,
        Field::Password,
        Field::More,
    ];
    assert_eq!(form.fields(), short);
    form.toggle(Field::More);
    assert!(!form.dirty, "showing more changes nothing");
    let shown = form.fields();
    assert_eq!(shown[..5], short);
    assert!(form.all_fields().iter().all(|field| shown.contains(field)));
    assert_eq!(shown.len(), form.all_fields().len() + 1);

    form.toggle(Field::More);
    form.set_auth(AuthMethod::Key);
    assert_eq!(
        form.fields()[2..],
        [
            Field::Auth,
            Field::KeyPath,
            Field::ImportKey,
            Field::Passphrase,
            Field::More
        ]
    );
}

/// A stored connection shows each field it uses without the switch, at its place.
#[test]
fn a_stored_connection_shows_every_field_it_uses() {
    let plain = Form::of(&stored(json!({})), false);
    assert_eq!(
        plain.fields(),
        [
            Field::Name,
            Field::Kind,
            Field::Host,
            Field::User,
            Field::Auth,
            Field::Password,
            Field::More
        ]
    );
    let used = [
        (json!({"port": 2222}), Field::Port),
        (json!({"jump_id": 3}), Field::Jump),
        (json!({"proxy_id": 3}), Field::Proxy),
        (json!({"credential_id": 3}), Field::Credential),
        (json!({"has_totp_seed": true}), Field::TotpSeed),
        (json!({"login_script_id": 3}), Field::Script),
        (json!({"default_view": "terminal"}), Field::View),
        (json!({"start_directory": "/srv"}), Field::StartDirectory),
        (json!({"notes": "x"}), Field::Notes),
        (json!({"theme_light": "x"}), Field::ThemeLight),
        (json!({"theme_dark": "x"}), Field::ThemeDark),
    ];
    for (extra, field) in used {
        let form = Form::of(&stored(extra), false);
        assert!(form.fields().contains(&field), "{field:?}");
        assert!(!plain.fields().contains(&field), "{field:?} unused");
    }
    let marked = Form::of(&stored(json!({})), true);
    assert!(marked.fields().contains(&Field::Favourite));
    let secret = Form::of(&stored(json!({"has_password": true})), false);
    assert!(
        secret
            .fields()
            .contains(&Field::Forget(SecretKind::Password))
    );
    let mut root = Form::of(&stored(json!({})), false);
    root.root.take_stored(&RootFiles {
        enabled: true,
        server_path: None,
    });
    assert!(root.fields().contains(&Field::RootFiles));
    assert!(root.fields().contains(&Field::RootServer));
}

/// A field stays where it is while the form is edited; stored, it stands in front.
#[test]
fn typing_moves_no_field() {
    let mut form = Form::of(&stored(json!({})), false);
    form.toggle(Field::More);
    let before = form.fields();
    form.edit(Edit::Notes("new".into()));
    form.edit(Edit::Port("2222".into()));
    assert_eq!(form.fields(), before);
    form.rebase(&stored(json!({"notes": "new", "port": 2222})), false);
    form.toggle(Field::More);
    assert!(form.fields().contains(&Field::Notes));
    assert!(form.fields().contains(&Field::Port));
}

/// An error at a field not in front shows it; one in front opens nothing.
#[test]
fn an_error_shows_the_field_it_is_about() {
    let mut form = Form::new(None);
    form.errors = vec![(Field::Host, "x".into())];
    form.show_errors();
    assert!(!form.more);
    form.errors = vec![(Field::Port, "x".into())];
    form.show_errors();
    assert!(form.fields().contains(&Field::Port));
}

/// The name follows the server and avoids the names beside it, whatever their case; a typed one
/// wins, and a stored connection's is never replaced.
#[test]
fn a_new_connections_name_is_suggested_from_its_server() {
    let mut form = Form::new(None);
    form.suggest_name(std::iter::empty());
    assert_eq!(form.chosen_name(), "");
    assert_eq!(
        form.plan().expect_err("no server"),
        [(Field::Host, "host_empty")],
        "the name is no second error"
    );
    form.edit(Edit::Host(" Example.org ".into()));
    form.suggest_name(std::iter::empty());
    assert_eq!(form.chosen_name(), "Example.org");
    form.suggest_name(["example.ORG", "Example.org (2)"].into_iter());
    assert_eq!(form.chosen_name(), "Example.org (3)");
    assert!(form.plan().is_ok());
    form.edit(Edit::Name("mine".into()));
    assert_eq!(form.chosen_name(), "mine");

    let mut old = Form::of(&stored(json!({})), false);
    assert_eq!(old.id(), Some(ConnectionId(7)));
    old.edit(Edit::Name(String::new()));
    old.suggest_name(std::iter::empty());
    assert_eq!(
        old.plan().expect_err("no name"),
        [(Field::Name, "name_empty")]
    );
}

/// The forms of a shared credential and a proxy are short as they are: no switch.
#[test]
fn a_credentials_form_has_no_switch() {
    let form = Form::new_credential(None);
    assert!(!form.fields().contains(&Field::More));
    assert_eq!(form.fields(), form.all_fields());
    let mut ftp = Form::new(None);
    ftp.set_kind(ConnectionKind::Ftp);
    assert!(ftp.fields().contains(&Field::More));
}
