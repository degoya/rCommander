//! Proxies (RC-130-76): saved with their password in one transaction, named by SSH connections
//! without a jump host alone, and kept while one names them.

use super::*;
use crate::{
    SECRET_COLUMNS, VaultMeta,
    connections::{
        AuthMethod, Connection, ConnectionDraft, ConnectionPatch, EndpointRule, moves_endpoint,
    },
};

/// A "ciphertext" that names the row it was sealed for.
fn sealed(row: &str) -> Result<Vec<u8>, &'static str> {
    Ok(format!("password/{row}").into_bytes())
}

fn draft(name: &str) -> ProxyDraft {
    ProxyDraft {
        name: name.into(),
        kind: ProxyKind::Socks5,
        host: "proxy.example.org".into(),
        port: None,
        username: Some("ops".into()),
    }
}

async fn create(db: &Db, name: &str, password: ProxyPassword) -> Proxy {
    let draft = draft(name);
    let save = ProxySave {
        target: ProxyTarget::Create(&draft),
        password,
    };
    db.save_proxy(&save, sealed).await.expect("saved")
}

async fn change(
    db: &Db,
    id: ProxyId,
    patch: &ProxyPatch,
    password: ProxyPassword,
) -> Result<Proxy, SaveError<&'static str>> {
    let save = ProxySave {
        target: ProxyTarget::Update { id, patch },
        password,
    };
    db.save_proxy(&save, sealed).await
}

fn code(result: Result<Proxy, SaveError<&'static str>>) -> &'static str {
    match result {
        Err(SaveError::Connection(error)) => error.code(),
        other => panic!("refused by the tree: {other:?}"),
    }
}

async fn ssh(db: &Db, name: &str, proxy: Option<ProxyId>) -> Connection {
    let draft = ConnectionDraft {
        proxy_id: proxy,
        ..ConnectionDraft::new(name, format!("{name}.example.org"))
    };
    db.create_connection(None, &draft).await.expect(name)
}

fn through(proxy: i64) -> ConnectionPatch {
    ConnectionPatch {
        proxy_id: Some(proxy),
        ..ConnectionPatch::default()
    }
}

async fn stored(db: &Db, id: ProxyId) -> Option<Vec<u8>> {
    db.stored_secret(SecretOwner::Proxy(id), SecretKind::Password)
        .await
        .expect("read")
}

#[tokio::test]
async fn a_proxy_is_saved_with_its_password_sealed_for_its_own_row() {
    let db = Db::open_in_memory().await.expect("open");
    let office = create(&db, " office ", ProxyPassword::Seal).await;
    assert_eq!((office.name.as_str(), office.port), ("office", 1080));
    assert!(office.has_password);
    assert_eq!(office.address(), "proxy.example.org:1080");
    assert_eq!(
        stored(&db, office.id).await,
        Some(format!("password/{}", office.id).into_bytes())
    );
    assert_eq!(db.stored_secrets(SECRET_COLUMNS).await.expect("count"), 1);
    let listed = db.proxies().await.expect("list");
    assert_eq!(db.connection_tree().await.expect("tree").proxies, listed);
    assert_eq!(listed, [office]);
}

#[tokio::test]
async fn a_change_keeps_the_password_until_it_is_cleared_or_the_user_goes() {
    let db = Db::open_in_memory().await.expect("open");
    let id = create(&db, "office", ProxyPassword::Seal).await.id;
    let patch = ProxyPatch {
        kind: Some(ProxyKind::Http),
        port: Some(3128),
        ..ProxyPatch::default()
    };
    let saved = change(&db, id, &patch, ProxyPassword::Keep)
        .await
        .expect("saved");
    assert_eq!((saved.kind, saved.port), (ProxyKind::Http, 3128));
    assert!(saved.has_password);

    let same = ProxyPatch::default();
    let cleared = change(&db, id, &same, ProxyPassword::Clear).await;
    assert!(!cleared.expect("cleared").has_password);
    change(&db, id, &same, ProxyPassword::Seal)
        .await
        .expect("again");
    let no_user = ProxyPatch {
        username: Some(String::new()),
        ..ProxyPatch::default()
    };
    let saved = change(&db, id, &no_user, ProxyPassword::Keep).await;
    let saved = saved.expect("saved");
    assert_eq!((saved.username, saved.has_password), (None, false));
    assert_eq!(stored(&db, id).await, None);
    assert_eq!(
        code(change(&db, id, &same, ProxyPassword::Seal).await),
        "proxy_user_empty"
    );
}

#[tokio::test]
async fn a_name_is_taken_once_ignoring_case_and_the_fields_are_checked() {
    let db = Db::open_in_memory().await.expect("open");
    create(&db, "Office", ProxyPassword::Keep).await;
    let other = create(&db, "home", ProxyPassword::Keep).await;
    let rename = ProxyPatch {
        name: Some("OFFICE".into()),
        ..ProxyPatch::default()
    };
    assert_eq!(
        code(change(&db, other.id, &rename, ProxyPassword::Keep).await),
        "name_taken"
    );
    let own = ProxyPatch {
        name: Some("HOME".into()),
        ..ProxyPatch::default()
    };
    change(&db, other.id, &own, ProxyPassword::Keep)
        .await
        .expect("its own name in another case");
    for (wrong, expected) in [
        (
            ProxyDraft {
                name: " ".into(),
                ..draft("a")
            },
            "name_empty",
        ),
        (
            ProxyDraft {
                host: " ".into(),
                ..draft("a")
            },
            "host_empty",
        ),
        (
            ProxyDraft {
                host: "a b".into(),
                ..draft("a")
            },
            "host_invalid",
        ),
        (
            ProxyDraft {
                port: Some(0),
                ..draft("a")
            },
            "port_invalid",
        ),
        (
            ProxyDraft {
                username: Some("a\nb".into()),
                ..draft("a")
            },
            "control_character",
        ),
    ] {
        let save = ProxySave {
            target: ProxyTarget::Create(&wrong),
            password: ProxyPassword::Keep,
        };
        let error = db.check_proxy_save(&save).await.expect_err(expected);
        assert_eq!(error.code(), expected);
        assert_eq!(code(db.save_proxy(&save, sealed).await), expected);
    }
}

#[tokio::test]
async fn a_proxy_in_use_is_kept_and_its_users_are_named() {
    let db = Db::open_in_memory().await.expect("open");
    let id = create(&db, "office", ProxyPassword::Seal).await.id;
    let web = ssh(&db, "web", Some(id)).await;
    let mail = ssh(&db, "mail", Some(id)).await;
    assert_eq!(web.proxy_id, Some(id));
    assert_eq!(db.proxy_users(id).await.expect("users"), [web.id, mail.id]);
    assert_eq!(db.proxy(id).await.expect("read").connections, 2);

    let error = db.delete_proxy(id).await.expect_err("in use");
    assert_eq!(error.code(), "proxy_in_use");
    assert!(error.to_string().contains("mail, web"), "{error}");
    assert!(stored(&db, id).await.is_some());

    db.update_connection(web.id, &through(0))
        .await
        .expect("cleared");
    db.delete_connection(mail.id).await.expect("deleted");
    db.delete_proxy(id).await.expect("free now");
    assert_eq!(db.stored_secrets(SECRET_COLUMNS).await.expect("count"), 0);
    assert_eq!(
        db.delete_proxy(id).await.expect_err("gone").code(),
        "proxy_not_found"
    );
}

#[tokio::test]
async fn deleting_a_folder_takes_its_connections_and_leaves_the_proxy() {
    let db = Db::open_in_memory().await.expect("open");
    let id = create(&db, "office", ProxyPassword::Keep).await.id;
    let folder = db.create_folder(None, "lab").await.expect("folder").id;
    let web = ssh(&db, "web", Some(id)).await;
    db.move_connection(web.id, Some(folder), None)
        .await
        .expect("moved");
    db.delete_folder(folder, true).await.expect("deleted");
    assert_eq!(db.proxy(id).await.expect("kept").connections, 0);
}

#[tokio::test]
async fn a_jump_host_and_a_proxy_exclude_each_other_in_both_orders() {
    let db = Db::open_in_memory().await.expect("open");
    let id = create(&db, "office", ProxyPassword::Keep).await.id;
    let bastion = ssh(&db, "bastion", None).await.id;
    let both = ConnectionDraft {
        jump_id: Some(bastion),
        proxy_id: Some(id),
        ..ConnectionDraft::new("both", "both.example.org")
    };
    let error = db.create_connection(None, &both).await.expect_err("both");
    assert_eq!(error.code(), "proxy_with_jump");
    let marked = db
        .create_marked_connection(None, &both, "source", "key")
        .await;
    assert_eq!(marked.expect_err("both").code(), "proxy_with_jump");

    let web = ssh(&db, "web", Some(id)).await.id;
    let jump = ConnectionPatch {
        jump_id: Some(bastion.0),
        ..ConnectionPatch::default()
    };
    let error = db
        .update_connection(web, &jump)
        .await
        .expect_err("a jump host too");
    assert_eq!(error.code(), "proxy_with_jump");

    let swapped = ConnectionPatch {
        proxy_id: Some(0),
        ..jump
    };
    db.update_connection(web, &swapped)
        .await
        .expect("one for the other");
    let error = db
        .update_connection(web, &through(id.0))
        .await
        .expect_err("a proxy too");
    assert_eq!(error.code(), "proxy_with_jump");

    // The first jump host has the proxy: the way out belongs to its entry.
    db.update_connection(bastion, &through(id.0))
        .await
        .expect("the outermost entry");
}

#[tokio::test]
async fn only_ssh_connections_name_a_proxy() {
    let db = Db::open_in_memory().await.expect("open");
    let id = create(&db, "office", ProxyPassword::Keep).await.id;
    let ftp = ConnectionDraft {
        kind: ConnectionKind::Ftp,
        auth_method: AuthMethod::Anonymous,
        proxy_id: Some(id),
        ..ConnectionDraft::new("ftp", "ftp.example.org")
    };
    let error = db.create_connection(None, &ftp).await.expect_err("FTP");
    assert_eq!(error.code(), "proxy_needs_ssh");
    let web = ssh(&db, "web", Some(id)).await.id;
    let to_ftp = ConnectionPatch {
        kind: Some(ConnectionKind::Ftp),
        auth_method: Some(AuthMethod::Anonymous),
        ..ConnectionPatch::default()
    };
    let error = db.update_connection(web, &to_ftp).await.expect_err("FTP");
    assert_eq!(error.code(), "proxy_needs_ssh");
    let error = db
        .update_connection(web, &through(99))
        .await
        .expect_err("no such proxy");
    assert_eq!(error.code(), "proxy_not_found");
    assert_eq!(db.connection(web).await.expect("kept").proxy_id, Some(id));
}

#[tokio::test]
async fn another_proxy_moves_the_endpoint_of_a_connection_that_holds_a_secret() {
    let db = Db::open_in_memory().await.expect("open");
    let id = create(&db, "office", ProxyPassword::Keep).await.id;
    let web = ssh(&db, "web", None).await;
    assert!(moves_endpoint(&web, &through(id.0)));
    assert!(!moves_endpoint(&web, &through(0)));
    db.set_connection_secret(web.id, SecretKind::Password, Some(b"sealed"))
        .await
        .expect("stored");
    let error = db
        .update_connection_with(web.id, &through(id.0), EndpointRule::KeepWhileSecretsHeld)
        .await
        .expect_err("needs the window");
    assert_eq!(error.code(), "endpoint_change_needs_gui");
    db.update_connection(web.id, &through(id.0))
        .await
        .expect("a person does");
}

#[test]
fn a_patch_moves_a_proxy_unless_it_only_renames_it() {
    let proxy = Proxy {
        id: ProxyId(1),
        name: "office".into(),
        kind: ProxyKind::Http,
        host: "2001:db8::1".into(),
        port: 3128,
        username: None,
        has_password: false,
        created_at: String::new(),
        updated_at: String::new(),
        connections: 0,
    };
    assert_eq!(proxy.address(), "[2001:db8::1]:3128");
    let same = ProxyPatch {
        name: Some("work".into()),
        kind: Some(ProxyKind::Http),
        host: Some(" 2001:db8::1 ".into()),
        port: Some(3128),
        username: Some(String::new()),
    };
    assert!(!same.moves(&proxy));
    for patch in [
        ProxyPatch {
            kind: Some(ProxyKind::Socks5),
            ..ProxyPatch::default()
        },
        ProxyPatch {
            host: Some("other".into()),
            ..ProxyPatch::default()
        },
        ProxyPatch {
            port: Some(1),
            ..ProxyPatch::default()
        },
        ProxyPatch {
            username: Some("ops".into()),
            ..ProxyPatch::default()
        },
    ] {
        assert!(patch.moves(&proxy), "{patch:?}");
    }
}

#[tokio::test]
async fn a_new_master_password_rewrites_the_proxies_passwords_too() {
    let db = Db::open_in_memory().await.expect("open");
    let id = create(&db, "office", ProxyPassword::Seal).await.id;
    let meta = VaultMeta {
        version: 1,
        kdf: "argon2id".into(),
        m_cost_kib: 64,
        t_cost: 1,
        p_cost: 1,
        salt: vec![1; 16],
        verifier: vec![2; 48],
    };
    db.insert_vault_meta(&meta).await.expect("vault");
    let mut seen = Vec::new();
    let rewritten = db
        .rekey_secrets(SECRET_COLUMNS, &meta, |column, row, value| {
            seen.push(format!("{}/{}/{row}", column.table, column.column));
            Ok::<_, &'static str>([value, b"!".as_slice()].concat())
        })
        .await
        .expect("rewritten");
    assert_eq!(rewritten, 1);
    assert_eq!(seen, [format!("proxies/password_enc/{id}")]);
    assert_eq!(
        stored(&db, id).await,
        Some(format!("password/{id}!").into_bytes())
    );
    db.hold_vault_key(Some(vec![9; 16]));
    let error = change(&db, id, &ProxyPatch::default(), ProxyPassword::Seal).await;
    assert_eq!(
        code(error),
        "database_error",
        "another key than the vault's"
    );
}

#[tokio::test]
async fn a_user_the_kind_of_proxy_cannot_send_is_refused() {
    let db = Db::open_in_memory().await.expect("db");
    let draft = |kind, user: &str| ProxyDraft {
        name: "office".into(),
        kind,
        host: "proxy.example.org".into(),
        port: None,
        username: Some(user.into()),
    };
    let long = "\u{20ac}".repeat(100);
    for refused in [
        draft(ProxyKind::Http, "domain:me"),
        draft(ProxyKind::Socks5, &long),
    ] {
        let save = ProxySave {
            target: ProxyTarget::Create(&refused),
            password: ProxyPassword::Keep,
        };
        let error = db.check_proxy_save(&save).await.expect_err("refused");
        assert_eq!(error.code(), "proxy_login_invalid");
    }
    // A change of the kind alone is checked against the stored user.
    let stored = draft(ProxyKind::Socks5, "domain:me");
    let save = ProxySave {
        target: ProxyTarget::Create(&stored),
        password: ProxyPassword::Keep,
    };
    let seal = |_: &str| Err::<Vec<u8>, &str>("nothing to seal");
    let Ok(proxy) = db.save_proxy(&save, seal).await else {
        panic!("saved");
    };
    let patch = ProxyPatch {
        kind: Some(ProxyKind::Http),
        ..ProxyPatch::default()
    };
    let save = ProxySave {
        target: ProxyTarget::Update {
            id: proxy.id,
            patch: &patch,
        },
        password: ProxyPassword::Keep,
    };
    let error = db.check_proxy_save(&save).await.expect_err("refused");
    assert_eq!(error.code(), "proxy_login_invalid");
}

/// A save between two reads never pairs the password of one address with another.
#[tokio::test]
async fn a_proxy_is_read_with_the_password_of_its_address() {
    let dir = tempfile::tempdir().expect("dir");
    let db = Db::open(&dir.path().join("rcommander.db"))
        .await
        .expect("open");
    let id = create(&db, "office", ProxyPassword::Seal).await.id;
    let saves = async {
        for host in ["a.example.org", "b.example.org"].repeat(25) {
            let patch = ProxyPatch {
                host: Some(host.to_owned()),
                ..ProxyPatch::default()
            };
            let save = ProxySave {
                target: ProxyTarget::Update { id, patch: &patch },
                password: ProxyPassword::Seal,
            };
            db.save_proxy(&save, |_| Ok::<_, ()>(host.as_bytes().to_vec()))
                .await
                .expect("saved");
        }
    };
    let reads = async {
        for _ in 0..100 {
            let (proxy, password) = db.proxy_with_password(id).await.expect("read");
            let password = password.expect("a password");
            if proxy.host == "proxy.example.org" {
                assert_eq!(password, sealed(&id.to_string()).expect("sealed"));
            } else {
                assert_eq!(password, proxy.host.as_bytes());
            }
        }
    };
    tokio::join!(saves, reads);
    let (last, password) = db.proxy_with_password(id).await.expect("read");
    assert_eq!(last.host, "b.example.org");
    assert_eq!(password.as_deref(), Some(b"b.example.org".as_slice()));
    let gone = db.proxy_with_password(ProxyId(99)).await;
    assert_eq!(gone.expect_err("none").code(), "proxy_not_found");
}
