use crate::{
    Db,
    connections::{
        Connection, ConnectionDraft, ConnectionError, ConnectionId, ConnectionPatch,
        ConnectionSave, EndpointRule, ProxyDraft, ProxyId, ProxyPassword, ProxySave, ProxyTarget,
        SaveError, SaveTarget,
    },
    login_scripts::LoginScriptFields,
};

/// The edit of a save that rewrites no setting.
type NoEdit = fn(Option<bool>, &Connection, &[ConnectionId]) -> bool;

const KEEP: EndpointRule = EndpointRule::KeepWhileSecretsHeld;

fn host(to: &str) -> ConnectionPatch {
    ConnectionPatch {
        host: Some(to.to_owned()),
        ..ConnectionPatch::default()
    }
}

async fn connection(db: &Db, name: &str) -> ConnectionId {
    db.create_connection(None, &ConnectionDraft::new(name, "example.org"))
        .await
        .expect("connection")
        .id
}

async fn proxy(db: &Db, name: &str) -> ProxyId {
    let draft = ProxyDraft {
        name: name.to_owned(),
        host: "proxy.example.org".to_owned(),
        ..ProxyDraft::default()
    };
    let save = ProxySave {
        target: ProxyTarget::Create(&draft),
        password: ProxyPassword::Keep,
    };
    db.save_proxy(&save, |_| Ok::<Vec<u8>, ()>(Vec::new()))
        .await
        .expect("proxy")
        .id
}

/// Another way: the jump host and the proxy, 0 for none, `None` as it is.
fn way(jump: Option<i64>, proxy: Option<i64>) -> ConnectionPatch {
    ConnectionPatch {
        jump_id: jump,
        proxy_id: proxy,
        ..ConnectionPatch::default()
    }
}

/// A stored password, as the vault's ciphertext would sit in the row.
async fn store_password(db: &Db, id: ConnectionId) {
    let mut writer = db.writer().await;
    sqlx::query("UPDATE connections SET password_enc = x'00' WHERE id = ?")
        .bind(id.0)
        .execute(&mut *writer)
        .await
        .expect("password");
}

/// `id` runs a script of `steps`.
async fn run_script(db: &Db, id: ConnectionId, name: &str, steps: &str) {
    let script = db
        .create_login_script(&LoginScriptFields {
            name,
            schema_version: 1,
            steps,
            step_timeout_ms: 15_000,
            total_timeout_ms: 120_000,
        })
        .await
        .expect("script")
        .id;
    let mut writer = db.writer().await;
    sqlx::query("UPDATE connections SET login_script_id = ? WHERE id = ?")
        .bind(script.0)
        .bind(id.0)
        .execute(&mut *writer)
        .await
        .expect("assigned");
}

fn refused(result: Result<Connection, ConnectionError>, id: ConnectionId) {
    assert!(
        matches!(result, Err(ConnectionError::EndpointChangeNeedsGui { id: held }) if held == id),
        "{result:?}"
    );
}

#[tokio::test]
async fn a_connection_holding_a_secret_keeps_its_endpoint_under_the_rule() {
    let db = Db::open_in_memory().await.expect("open");
    let id = connection(&db, "web").await;
    // Nothing held yet: the endpoint moves.
    db.update_connection_with(id, &host("a.example.org"), KEEP)
        .await
        .expect("no secret, free to move");

    store_password(&db, id).await;
    for patch in [
        host("evil.example.org"),
        ConnectionPatch {
            port: Some(2222),
            ..ConnectionPatch::default()
        },
        ConnectionPatch {
            username: Some("root".to_owned()),
            ..ConnectionPatch::default()
        },
    ] {
        refused(db.update_connection_with(id, &patch, KEEP).await, id);
    }
    assert_eq!(
        db.connection(id).await.expect("read").host,
        "a.example.org",
        "nothing written"
    );
    let renamed = ConnectionPatch {
        name: Some("web2".to_owned()),
        ..ConnectionPatch::default()
    };
    db.update_connection_with(id, &renamed, KEEP)
        .await
        .expect("a rename is no endpoint change");
    db.update_connection_with(id, &host("b.example.org"), KEEP)
        .await
        .expect_err("still held");
    db.update_connection(id, &host("b.example.org"))
        .await
        .expect("the window's change is free");
}

#[tokio::test]
async fn a_login_script_that_sends_a_secret_counts_as_holding_one() {
    let db = Db::open_in_memory().await.expect("open");
    let typed = connection(&db, "typed").await;
    run_script(
        &db,
        typed,
        "typed",
        r#"[{"step":"send_text","text":"sudo -i","newline":true}]"#,
    )
    .await;
    db.update_connection_with(typed, &host("a.example.org"), KEEP)
        .await
        .expect("a script without a secret moves");

    let secret = connection(&db, "secret").await;
    run_script(
        &db,
        secret,
        "secret",
        r#"[{"step":"wait_for","pattern":"word:"},{"step":"send_secret","source":1}]"#,
    )
    .await;
    refused(
        db.update_connection_with(secret, &host("a.example.org"), KEEP)
            .await,
        secret,
    );
}

/// The save of the manager's form judges in its own transaction too, and writes nothing then.
#[tokio::test]
async fn a_save_refuses_the_endpoint_change_before_it_writes() {
    let db = Db::open_in_memory().await.expect("open");
    let id = connection(&db, "web").await;
    store_password(&db, id).await;
    let patch = host("evil.example.org");
    let save = ConnectionSave {
        target: SaveTarget::Update { id, patch: &patch },
        secrets: Vec::new(),
        login_script: None,
        credential: None,
    };
    let result = db
        .save_connection_with(
            &save,
            KEEP,
            |_, _| Ok::<Vec<u8>, ()>(Vec::new()),
            None::<(&str, NoEdit)>,
        )
        .await;
    assert!(
        matches!(
            result,
            Err(SaveError::Connection(
                ConnectionError::EndpointChangeNeedsGui { .. }
            ))
        ),
        "{result:?}"
    );
    assert_eq!(db.connection(id).await.expect("read").host, "example.org");
    db.save_connection(
        &save,
        |_, _| Ok::<Vec<u8>, ()>(Vec::new()),
        None::<(&str, NoEdit)>,
    )
    .await
    .expect("free without the rule");
}

/// RC-130-76: what goes out through a proxy keeps its proxy and jump host, a secret held or not.
#[tokio::test]
async fn a_connection_behind_a_proxy_keeps_its_way_under_the_rule() {
    let db = Db::open_in_memory().await.expect("open");
    let office = proxy(&db, "office").await;
    let other = proxy(&db, "other").await;
    let bastion = connection(&db, "bastion").await;
    let web = connection(&db, "web").await;
    // Where the way has no proxy, naming one is free without a secret.
    db.update_connection_with(web, &way(None, Some(office.0)), KEEP)
        .await
        .expect("a first proxy");
    for patch in [
        way(None, Some(0)),
        way(None, Some(other.0)),
        way(Some(bastion.0), Some(0)),
    ] {
        refused(db.update_connection_with(web, &patch, KEEP).await, web);
    }
    assert_eq!(
        db.connection(web).await.expect("read").proxy_id,
        Some(office)
    );
    // The same way again and another host are no other way.
    let same = ConnectionPatch {
        host: Some("a.example.org".to_owned()),
        ..way(Some(0), Some(office.0))
    };
    db.update_connection_with(web, &same, KEEP)
        .await
        .expect("the way stays");
    db.update_connection(web, &way(Some(bastion.0), Some(0)))
        .await
        .expect("the window's change is free");
}

#[tokio::test]
async fn a_jump_host_behind_a_proxy_stays_in_front_under_the_rule() {
    let db = Db::open_in_memory().await.expect("open");
    let office = proxy(&db, "office").await;
    let bastion = connection(&db, "bastion").await;
    let inner = connection(&db, "inner").await;
    let web = connection(&db, "web").await;
    let direct = connection(&db, "direct").await;
    for (id, patch) in [
        (bastion, way(None, Some(office.0))),
        (inner, way(Some(bastion.0), None)),
        (web, way(Some(inner.0), None)),
    ] {
        db.update_connection(id, &patch).await.expect("the chain");
    }
    // The last of the chain holds a secret, the hosts in front of it none.
    store_password(&db, web).await;
    for (id, patch) in [
        (web, way(Some(0), None)),
        (web, way(Some(bastion.0), None)),
        (inner, way(Some(0), None)),
        (inner, way(Some(direct.0), None)),
        (bastion, way(None, Some(0))),
        (bastion, way(Some(direct.0), Some(0))),
    ] {
        refused(db.update_connection_with(id, &patch, KEEP).await, id);
    }
    // Without the proxy the secret at the end still holds the chain (RC-130-78).
    db.update_connection(bastion, &way(None, Some(0)))
        .await
        .expect("the window's change is free");
    refused(
        db.update_connection_with(inner, &way(Some(direct.0), None), KEEP)
            .await,
        inner,
    );
}

/// RC-130-78: a jump host keeps its endpoint and way while a connection behind it holds a secret.
#[tokio::test]
async fn a_jump_host_keeps_its_endpoint_while_a_secret_is_behind_it() {
    let db = Db::open_in_memory().await.expect("open");
    let office = proxy(&db, "office").await;
    let mut chain = Vec::new();
    // Four hops, the most a chain may have, and the connection they lead to.
    for name in ["first", "second", "third", "fourth", "web"] {
        let id = connection(&db, name).await;
        if let Some(front) = chain.last().copied() {
            let ConnectionId(front) = front;
            db.update_connection(id, &way(Some(front), None))
                .await
                .expect("the chain");
        }
        chain.push(id);
    }
    let other = connection(&db, "other").await;
    let (first, third, web) = (chain[0], chain[2], chain[4]);
    db.update_connection_with(first, &host("a.example.org"), KEEP)
        .await
        .expect("no secret behind it yet");

    store_password(&db, web).await;
    for id in [first, third] {
        for patch in [
            host("evil.example.org"),
            ConnectionPatch {
                port: Some(2222),
                ..ConnectionPatch::default()
            },
            ConnectionPatch {
                username: Some("mallory".to_owned()),
                ..ConnectionPatch::default()
            },
            way(Some(other.0), None),
        ] {
            refused(db.update_connection_with(id, &patch, KEEP).await, id);
        }
    }
    refused(
        db.update_connection_with(first, &way(None, Some(office.0)), KEEP)
            .await,
        first,
    );
    assert!(db.carries_secrets(first).await.expect("look"));
    assert!(!db.carries_secrets(other).await.expect("look"));
    let error = db.carries_secrets(ConnectionId(999)).await;
    assert!(matches!(
        error,
        Err(ConnectionError::ConnectionNotFound { .. })
    ));
    // A name is no way, and the person in the window is free.
    let renamed = ConnectionPatch {
        name: Some("gate".to_owned()),
        ..ConnectionPatch::default()
    };
    db.update_connection_with(first, &renamed, KEEP)
        .await
        .expect("a rename");
    db.update_connection(first, &host("b.example.org"))
        .await
        .expect("the window's change is free");
}

/// What sends a secret without storing one with the connection counts behind a jump host too.
#[tokio::test]
async fn a_script_that_sends_a_secret_behind_a_jump_host_counts() {
    let db = Db::open_in_memory().await.expect("open");
    let gate = connection(&db, "gate").await;
    let web = connection(&db, "web").await;
    db.update_connection(web, &way(Some(gate.0), None))
        .await
        .expect("behind it");
    run_script(
        &db,
        web,
        "login",
        r#"[{"step":"send_secret","secret":"password"}]"#,
    )
    .await;
    refused(
        db.update_connection_with(gate, &host("a.example.org"), KEEP)
            .await,
        gate,
    );
}
