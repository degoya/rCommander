//! Proxies in the manager against a real engine (RC-130-76): a new one saved from its own form,
//! an SSH connection that names it, renamed, and not deleted while it is used.

use std::{sync::Arc, time::Duration};

use rc_db::{Db, SECRET_COLUMNS};
use rc_engine::{Command, Outcome, ProxyId, ProxyKind, SecretKind, SecretParam};
use rc_vault::{KdfParams, ManualClock, SecretString, Vault, VaultOptions};
use rcubes::list::Naming;
use tempfile::TempDir;

use super::*;
use crate::app::{
    Message,
    connections::{ConnMsg, NameFor, Pending, form::Edit, tree_fixture::click},
    harness::Harness,
};

/// The window over an engine whose vault is open and derives in milliseconds.
async fn harness() -> (TempDir, Harness) {
    let root = tempfile::tempdir().expect("temp dir");
    let db = Db::open_in_memory().await.expect("db");
    let harness = Harness::on_db(root.path(), db.clone()).await;
    let engine = harness.app.engine();
    let options = VaultOptions {
        clock: Arc::new(ManualClock::new()),
        kdf: KdfParams {
            m_cost_kib: 64,
            t_cost: 1,
            p_cost: 1,
        },
        failure_delay: Duration::ZERO,
        secret_columns: SECRET_COLUMNS,
    };
    let vault = Vault::open_with(db, options).await.expect("vault");
    assert!(engine.attach_vault(vault));
    engine
        .dispatch(Command::CreateVault {
            password: SecretParam::from("correct horse battery"),
        })
        .await
        .expect("vault created");
    (root, harness)
}

fn manager(harness: &Harness) -> &ConnectionManager {
    harness
        .app
        .connections
        .as_ref()
        .expect("the manager is open")
}

async fn send(harness: &mut Harness, message: ConnMsg) {
    harness.send(Message::Connections(message)).await;
}

/// The proxy `office` with a login, saved from its form.
async fn saved_proxy(harness: &mut Harness) -> ProxyId {
    harness.press("Ctrl+F").await;
    harness.settle().await;
    send(harness, ConnMsg::NewProxy).await;
    send(harness, ConnMsg::ProxyKind(ProxyKind::Http)).await;
    send(harness, ConnMsg::Edit(Edit::Name("office".into()))).await;
    send(
        harness,
        ConnMsg::Edit(Edit::Host("proxy.example.org".into())),
    )
    .await;
    send(harness, ConnMsg::Edit(Edit::User("deploy".into()))).await;
    let typed = SecretString::from("canary-gui-proxy-1");
    send(harness, ConnMsg::Secret(SecretKind::Password, typed)).await;
    send(harness, ConnMsg::Save).await;
    harness.settle().await;
    let manager = manager(harness);
    let Some(TreeItem::Proxy(id)) = manager.tree.cursor else {
        panic!("the cursor on the saved proxy: {:?}", manager.note);
    };
    id
}

/// An SSH connection `web` through `proxy`, saved from its form.
async fn saved_connection(harness: &mut Harness, proxy: ProxyId) {
    send(harness, ConnMsg::NewConnection).await;
    send(harness, ConnMsg::Edit(Edit::Name("web".into()))).await;
    send(harness, ConnMsg::Edit(Edit::Host("web.example.org".into()))).await;
    send(harness, ConnMsg::Proxy(Some(proxy))).await;
    send(harness, ConnMsg::Save).await;
    harness.settle().await;
}

#[tokio::test]
async fn a_proxy_is_saved_from_its_form_and_shown_at_the_root() {
    let (_root, mut harness) = harness().await;
    let id = saved_proxy(&mut harness).await;
    let manager = manager(&harness);
    let proxy = manager.tree.proxy(id).expect("in the tree");
    assert_eq!((proxy.kind, proxy.port), (ProxyKind::Http, 8080));
    assert!(proxy.has_password);
    let rows = manager.tree.rows();
    let row = rows.last().expect("a row");
    assert_eq!(row.item, TreeItem::Proxy(id));
    assert_eq!((row.name, row.detail), ("office", "proxy.example.org"));
    let form = manager.form.as_ref().expect("its form");
    assert_eq!(form.proxy_id(), Some(id));
    assert!(!form.dirty);
}

#[tokio::test]
async fn a_user_without_a_password_is_saved_with_a_warning() {
    let (_root, mut harness) = harness().await;
    harness.press("Ctrl+F").await;
    harness.settle().await;
    send(&mut harness, ConnMsg::NewProxy).await;
    send(&mut harness, ConnMsg::Edit(Edit::Name("office".into()))).await;
    send(&mut harness, ConnMsg::Edit(Edit::Host("proxy".into()))).await;
    send(&mut harness, ConnMsg::Edit(Edit::User("deploy".into()))).await;
    send(&mut harness, ConnMsg::Save).await;
    let note = manager(&harness).note.clone();
    assert_eq!(note, Some((error_text("proxy_password_missing"), true)));
}

#[tokio::test]
async fn a_used_proxy_is_not_deleted_and_an_unused_one_after_a_question() {
    let (_root, mut harness) = harness().await;
    let id = saved_proxy(&mut harness).await;
    saved_connection(&mut harness, id).await;
    let proxy = manager(&harness).tree.proxy(id).expect("in the tree");
    assert_eq!(proxy.connections, 1);

    send(&mut harness, click(TreeItem::Proxy(id))).await;
    harness.press("F8").await;
    let shown = manager(&harness);
    assert_eq!(shown.pending, None, "no question");
    assert_eq!(shown.note, Some((error_text("proxy_in_use"), true)));

    let web = manager(&harness).tree.tree.connections[0].id;
    let delete = Command::DeleteConnection { id: web };
    harness.app.engine().dispatch(delete).await.expect("gone");
    harness.settle().await;
    send(&mut harness, click(TreeItem::Proxy(id))).await;
    harness.press("F8").await;
    assert!(matches!(
        manager(&harness).pending,
        Some(Pending::Delete { item: TreeItem::Proxy(at), .. }) if at == id
    ));
    send(&mut harness, ConnMsg::Confirm(true)).await;
    harness.settle().await;
    let Ok(Outcome::ConnectionTree { tree }) = harness
        .app
        .engine()
        .dispatch(Command::ListConnections)
        .await
    else {
        panic!("a tree");
    };
    assert!(tree.proxies.is_empty());
}

#[tokio::test]
async fn f2_renames_a_proxy_and_it_cannot_be_cut() {
    let (_root, mut harness) = harness().await;
    let id = saved_proxy(&mut harness).await;
    send(&mut harness, click(TreeItem::Proxy(id))).await;
    harness.press("Ctrl+X").await;
    assert_eq!(manager(&harness).clipboard, None);
    harness.press("F2").await;
    assert!(matches!(
        &manager(&harness).pending,
        Some(Pending::Name { target: NameFor::Rename(TreeItem::Proxy(_)), text }) if text == "office"
    ));
    send(
        &mut harness,
        ConnMsg::Naming(Naming::Typed("branch".into())),
    )
    .await;
    send(&mut harness, ConnMsg::Naming(Naming::Take)).await;
    harness.settle().await;
    let proxy = manager(&harness).tree.proxy(id).expect("in the tree");
    assert_eq!(proxy.name, "branch");
    assert!(proxy.has_password, "a new name keeps the password");
}

/// Left and Right walk the proxies, and nothing changes while a jump host is chosen.
#[tokio::test]
async fn the_arrows_choose_the_proxy() {
    let (_root, mut harness) = harness().await;
    let id = saved_proxy(&mut harness).await;
    let manager = harness.app.connections.as_mut().expect("open");
    manager.form = Some(Form::new(None));
    manager.focus = Focus::Field(Field::Proxy);
    let chosen = |manager: &ConnectionManager| manager.form.as_ref().and_then(|form| form.proxy);
    let space: rc_engine::Chord = "Space".parse().expect("chord");
    manager.key(&space, false);
    assert_eq!(chosen(manager), Some(id));
    manager.key(&space, false);
    assert_eq!(chosen(manager), None, "round to none");
    if let Some(form) = &mut manager.form {
        form.set_jump(Some(rc_engine::ConnectionId(1)));
    }
    manager.key(&space, false);
    assert_eq!(chosen(manager), None);
}
