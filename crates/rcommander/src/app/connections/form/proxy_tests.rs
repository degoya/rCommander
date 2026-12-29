use rc_engine::{
    Connection, ConnectionId, ConnectionKind, Proxy, ProxyFields, ProxyId, ProxyKind, ProxyPatch,
    ProxySecret, SaveFields, SecretKind,
};
use rc_vault::SecretString;
use serde_json::json;

use super::{Field, Form};
use crate::app::connections::form::Edit;

fn stored(has_password: bool) -> Proxy {
    Proxy {
        id: ProxyId(4),
        name: "office".to_owned(),
        kind: ProxyKind::Socks5,
        host: "proxy.example.org".to_owned(),
        port: 1080,
        username: Some("deploy".to_owned()),
        has_password,
        created_at: String::new(),
        updated_at: String::new(),
        connections: 1,
    }
}

fn connection(jump: Option<i64>, proxy: Option<i64>) -> Connection {
    serde_json::from_value(json!({
        "id": 7, "folder_id": null, "name": "web", "kind": "ssh", "host": "example.org",
        "port": 22, "username": "deploy", "auth_method": "password", "key_path": null,
        "login_script_id": null, "default_view": "files", "start_directory": null,
        "notes": null, "sort_order": 0, "created_at": "", "updated_at": "",
        "has_password": false, "has_key": false, "has_passphrase": false, "key": null,
        "jump_id": jump, "proxy_id": proxy
    }))
    .expect("a connection")
}

#[test]
fn a_new_proxy_becomes_a_draft_with_its_password() {
    let mut form = Form::new_proxy();
    assert!(form.is_proxy() && !form.is_connection() && !form.is_credential());
    assert!(!form.is_stored());
    assert_eq!(
        form.all_fields(),
        [
            Field::Name,
            Field::ProxyKind,
            Field::Host,
            Field::Port,
            Field::User,
            Field::Password,
        ]
    );
    form.edit(Edit::Name(" office ".into()));
    form.edit(Edit::Host(" proxy.example.org ".into()));
    form.edit(Edit::User("deploy".into()));
    form.secret(
        SecretKind::Password,
        SecretString::from("canary-proxy-form"),
    );
    let plan = form.proxy_plan().expect("valid");
    assert!(plan.stores_secrets());
    assert!(!format!("{plan:?}").contains("canary-proxy-form"));
    let ProxyFields::Create { proxy } = plan.fields else {
        panic!("a new proxy");
    };
    assert_eq!(proxy.name, "office");
    assert_eq!(proxy.host, "proxy.example.org");
    assert_eq!(proxy.port, Some(1080));
    assert_eq!(proxy.username.as_deref(), Some("deploy"));
}

#[test]
fn the_port_follows_the_kind_until_it_is_typed() {
    let mut form = Form::new_proxy();
    form.set_proxy_kind(ProxyKind::Http);
    assert_eq!(form.port, "8080");
    form.edit(Edit::Port("3128".into()));
    form.set_proxy_kind(ProxyKind::Socks5);
    assert_eq!(form.port, "3128");
}

#[test]
fn a_change_sends_only_what_changed() {
    let mut form = Form::of_proxy(&stored(true));
    let plan = form.proxy_plan().expect("valid");
    assert_eq!(
        plan.fields,
        ProxyFields::Update {
            id: ProxyId(4),
            patch: ProxyPatch::default(),
        }
    );
    assert!(plan.password.is_none());
    form.edit(Edit::Port("1081".into()));
    form.edit(Edit::User(String::new()));
    form.toggle(Field::Forget(SecretKind::Password));
    let plan = form.proxy_plan().expect("valid");
    assert!(matches!(plan.password, Some(ProxySecret::Clear)));
    assert!(!plan.stores_secrets(), "removing one needs no open vault");
    assert_eq!(
        plan.fields,
        ProxyFields::Update {
            id: ProxyId(4),
            patch: ProxyPatch {
                port: Some(1081),
                username: Some(String::new()),
                ..ProxyPatch::default()
            },
        }
    );
}

#[test]
fn what_cannot_be_saved_stands_at_its_field() {
    let mut form = Form::new_proxy();
    form.edit(Edit::Port("0".into()));
    form.secret(SecretKind::Password, SecretString::from("x"));
    assert_eq!(
        form.proxy_plan().expect_err("invalid"),
        [
            (Field::Name, "name_empty"),
            (Field::Host, "host_empty"),
            (Field::Port, "port_invalid"),
            (Field::User, "proxy_user_empty"),
        ]
    );
    for code in ["proxy_not_found", "proxy_with_jump", "proxy_needs_ssh"] {
        assert_eq!(form.field_of(code), Some(Field::Proxy), "{code}");
    }
    assert_eq!(form.field_of("proxy_login_invalid"), Some(Field::User));
}

/// One or the other: while one is chosen, the other cannot be.
#[test]
fn a_jump_host_and_a_proxy_switch_each_other_off() {
    let mut form = Form::of(&connection(None, None), false);
    assert!(!form.jump_blocked() && !form.proxy_blocked());
    form.set_proxy(Some(ProxyId(4)));
    assert!(form.jump_blocked());
    form.set_jump(Some(ConnectionId(2)));
    assert_eq!(form.jump, None, "refused beside a proxy");
    form.set_proxy(None);
    form.set_jump(Some(ConnectionId(2)));
    assert!(form.proxy_blocked());
    form.set_proxy(Some(ProxyId(4)));
    assert_eq!(form.proxy, None, "refused beside a jump host");
}

#[test]
fn a_connection_sends_its_proxy_and_zero_for_none() {
    let patch = |form: &Form| {
        let SaveFields::Update { patch, .. } = form.plan().expect("valid").fields else {
            panic!("a change");
        };
        patch.proxy_id
    };
    let mut form = Form::of(&connection(None, Some(4)), false);
    assert_eq!(form.proxy, Some(ProxyId(4)));
    assert_eq!(patch(&form), None, "unchanged");
    form.set_proxy(None);
    assert_eq!(patch(&form), Some(0));
    form.set_proxy(Some(ProxyId(5)));
    assert_eq!(patch(&form), Some(5));

    let mut new = Form::new(None);
    new.edit(Edit::Name("web".into()));
    new.edit(Edit::Host("web.example.org".into()));
    new.set_proxy(Some(ProxyId(4)));
    let SaveFields::Create {
        connection: draft, ..
    } = new.plan().expect("valid").fields
    else {
        panic!("a new connection");
    };
    assert_eq!(draft.proxy_id, Some(ProxyId(4)));
}

/// Only SSH goes through a proxy; another protocol drops the choice and does not show it.
#[test]
fn another_protocol_drops_the_proxy() {
    let mut form = Form::of(&connection(None, Some(4)), false);
    assert!(form.all_fields().contains(&Field::Proxy));
    form.set_kind(ConnectionKind::Ftps);
    assert_eq!(form.proxy, None);
    assert!(!form.all_fields().contains(&Field::Proxy));
}

/// Another way stored elsewhere comes into a form with edits, unless the person chose one here.
#[test]
fn a_way_stored_elsewhere_stays_when_the_form_is_saved() {
    let way = |form: &Form| {
        let SaveFields::Update { patch, .. } = form.plan().expect("valid").fields else {
            panic!("a change");
        };
        (patch.jump_id, patch.proxy_id)
    };
    for (before, after) in [
        ((None, None), (None, Some(4))),
        ((None, Some(4)), (None, Some(5))),
        ((None, Some(4)), (Some(2), None)),
        ((Some(2), None), (None, None)),
    ] {
        let mut form = Form::of(&connection(before.0, before.1), false);
        form.edit(Edit::Name("renamed".into()));
        form.rebase(&connection(after.0, after.1), false);
        assert_eq!(form.jump, after.0.map(ConnectionId), "{after:?}");
        assert_eq!(form.proxy, after.1.map(ProxyId), "{after:?}");
        assert_eq!(way(&form), (None, None), "nothing of the way is sent");
        assert_eq!(form.name, "renamed");
    }

    // Chosen here: it is what the person saves.
    let mut form = Form::of(&connection(None, Some(4)), false);
    form.set_proxy(Some(ProxyId(5)));
    form.rebase(&connection(None, Some(6)), false);
    assert_eq!(way(&form), (None, Some(5)));

    // Another protocol has no way to take over.
    let mut form = Form::of(&connection(None, None), false);
    form.set_kind(ConnectionKind::Ftps);
    form.rebase(&connection(None, Some(4)), false);
    assert_eq!(form.proxy, None);
}
