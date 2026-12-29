//! The window's side of opening the vault through the system: the question for the master password
//! waits for the keychain once, and goes on by itself when it opened the vault.

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU32, Ordering},
};

use rc_db::Db;
use rc_engine::{
    Command, DeviceKey, EngineEvent, Keychain, KeychainError, PanelId, SecretParam, VaultStateKind,
};
use rc_vault::SecretString;
use tempfile::TempDir;

use crate::{
    app::{
        Effect, Message,
        connections::ConnMsg,
        harness::Harness,
        vault_password::{Purpose, VaultPasswordMsg, Which},
    },
    i18n::t,
    recover::LockOrRecover as _,
};

const MASTER: &str = "master-canary-1";

/// One entry, given out unless it is told to refuse.
#[derive(Default)]
struct Fake {
    key: Mutex<Option<DeviceKey>>,
    refuses: AtomicBool,
    reads: AtomicU32,
}

#[async_trait::async_trait]
impl Keychain for Fake {
    async fn look(&self) -> Result<(), KeychainError> {
        Ok(())
    }

    async fn store(&self, _entry: &str, key: DeviceKey) -> Result<(), KeychainError> {
        *self.key.lock_or_recover("fake") = Some(key);
        Ok(())
    }

    async fn read(&self, _entry: &str) -> Result<DeviceKey, KeychainError> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        if self.refuses.load(Ordering::Relaxed) {
            return Err(KeychainError::Refused);
        }
        self.key
            .lock_or_recover("fake")
            .clone()
            .ok_or(KeychainError::NotFound)
    }

    async fn delete(&self, _entry: &str) -> Result<(), KeychainError> {
        *self.key.lock_or_recover("fake") = None;
        Ok(())
    }
}

/// A window after a start on `db`.
async fn window(db: &Db, keychain: &Arc<Fake>) -> (TempDir, Harness) {
    let root = tempfile::tempdir().expect("temp dir");
    let harness = Harness::on_db(root.path(), db.clone()).await;
    // The vault, attached as the start does.
    let _ = harness.app.engine().dispatch(Command::GetVaultStatus).await;
    let engine = harness.app.engine();
    if engine.vault().is_none() {
        let vault = rc_vault::Vault::open(db.clone()).await.expect("vault");
        engine.attach_vault(vault);
    }
    engine.attach_system_unlock(keychain.clone()).await;
    (root, harness)
}

/// A database whose vault the keychain opens, switched on in the settings' dialog.
async fn switched_on() -> (Db, Arc<Fake>) {
    let db = Db::open_in_memory().await.expect("db");
    let keychain = Arc::<Fake>::default();
    let (_root, mut harness) = window(&db, &keychain).await;
    let create = Command::CreateVault {
        password: SecretParam::from(MASTER),
    };
    harness.app.engine().dispatch(create).await.expect("vault");
    let send = |message| Message::VaultPassword(message);
    harness
        .send(send(VaultPasswordMsg::SystemToggled(true)))
        .await;
    let dialog = harness.app.vault_password.as_ref().expect("the warning");
    assert_eq!(dialog.purpose, Purpose::SystemUnlock);
    harness.send(send(VaultPasswordMsg::Submit)).await;
    assert!(
        harness
            .app
            .vault_password
            .as_ref()
            .is_some_and(|dialog| dialog.problem.is_some()),
        "nothing typed"
    );
    assert!(!harness.app.engine().system_unlock_on());
    let typed = VaultPasswordMsg::Input(Which::Current, SecretString::from(MASTER));
    harness.send(send(typed)).await;
    harness.send(send(VaultPasswordMsg::Submit)).await;
    assert!(harness.app.vault_password.is_none(), "done, it closes");
    assert!(harness.app.engine().system_unlock_on());
    (db, keychain)
}

/// A command a locked vault refused, as a panel's connection sends it.
fn refused() -> Message {
    Message::VaultRefused(PanelId::Left, vec![Command::GetVaultStatus])
}

fn state(harness: &Harness) -> VaultStateKind {
    let vault = harness.app.engine().vault().expect("a vault");
    vault.status().state
}

#[tokio::test]
async fn the_first_question_answers_itself_and_the_next_one_asks() {
    let (db, keychain) = switched_on().await;
    let (_root, mut harness) = window(&db, &keychain).await;
    harness.send(refused()).await;
    assert_eq!(state(&harness), VaultStateKind::Unlocked);
    assert!(harness.app.connections.is_none(), "the prompt went");
    let lock = harness.app.engine().dispatch(Command::LockVault).await;
    lock.expect("locked");
    harness.send(refused()).await;
    let manager = harness.app.connections.as_ref().expect("the prompt");
    let prompt = manager.prompt.as_ref().expect("asks");
    assert!(!prompt.busy, "the master password is asked for");
    assert_eq!(state(&harness), VaultStateKind::Locked);
}

#[tokio::test]
async fn a_refusal_leaves_an_ordinary_question() {
    let (db, keychain) = switched_on().await;
    keychain.refuses.store(true, Ordering::Relaxed);
    let (_root, mut harness) = window(&db, &keychain).await;
    harness.send(refused()).await;
    let manager = harness.app.connections.as_ref().expect("the prompt");
    assert!(!manager.prompt.as_ref().expect("asks").busy);
    assert_eq!(
        harness.app.info.as_deref(),
        Some(t!("system_unlock.refused"))
    );
    assert_eq!(state(&harness), VaultStateKind::Locked);
}

#[tokio::test]
async fn switched_off_nothing_opens_by_itself() {
    let (db, keychain) = switched_on().await;
    let (_root, mut harness) = window(&db, &keychain).await;
    let off = VaultPasswordMsg::SystemToggled(false);
    harness.send(Message::VaultPassword(off)).await;
    assert_eq!(
        harness.app.info.as_deref(),
        Some(t!("system_unlock.off_done"))
    );
    assert!(keychain.key.lock_or_recover("fake").is_none());
    harness.send(refused()).await;
    assert_eq!(state(&harness), VaultStateKind::Locked);
    assert!(harness.app.connections.is_some(), "the prompt asks");
}

/// Somebody connects to a tunnel a person started, with nobody at the window: the question opens and
/// the keychain is left alone, until a command of the window waits for the answer.
#[tokio::test]
async fn a_question_nobody_at_the_window_asked_for_takes_no_try() {
    let (db, keychain) = switched_on().await;
    let (_root, mut harness) = window(&db, &keychain).await;
    let secret = rc_engine::SecretRef {
        connection: rc_engine::ConnectionId(1),
        kind: rc_engine::SecretKind::Password,
    };
    harness
        .send(Message::Engine(EngineEvent::SecretNeeded { secret }))
        .await;
    let manager = harness.app.connections.as_ref().expect("the prompt");
    assert!(!manager.prompt.as_ref().expect("asks").busy);
    assert_eq!(keychain.reads.load(Ordering::Relaxed), 0);
    assert_eq!(state(&harness), VaultStateKind::Locked);
    harness.send(refused()).await;
    assert_eq!(keychain.reads.load(Ordering::Relaxed), 1);
    assert_eq!(state(&harness), VaultStateKind::Unlocked);
}

/// Cancel while the keychain still asks means no, whatever it answers.
#[tokio::test]
async fn a_cancelled_warning_leaves_it_off() {
    let db = Db::open_in_memory().await.expect("db");
    let keychain = Arc::<Fake>::default();
    let (_root, mut harness) = window(&db, &keychain).await;
    let password = SecretParam::from(MASTER);
    let engine = harness.app.engine().clone();
    engine
        .dispatch(Command::CreateVault { password })
        .await
        .expect("vault");
    for message in [
        VaultPasswordMsg::SystemToggled(true),
        VaultPasswordMsg::Input(Which::Current, SecretString::from(MASTER)),
    ] {
        harness.send(Message::VaultPassword(message)).await;
    }
    let mut effects = harness.app.on_vault_password(VaultPasswordMsg::Submit);
    let Some(Effect::VaultPassword(change)) = effects.pop() else {
        panic!("sent");
    };
    harness
        .send(Message::VaultPassword(VaultPasswordMsg::Cancel))
        .await;
    let answer = change.run(engine.clone()).await;
    assert!(engine.system_unlock_on(), "it was done before the no");
    harness.send(answer).await;
    assert!(!engine.system_unlock_on());
    assert!(keychain.key.lock_or_recover("fake").is_none());
    assert_eq!(
        harness.app.info.as_deref(),
        Some(t!("system_unlock.off_done"))
    );
}

/// Cancel at the question for the master password, while the keychain still asks, means no.
#[tokio::test]
async fn a_cancelled_question_opens_nothing_later() {
    let (db, keychain) = switched_on().await;
    let (_root, mut harness) = window(&db, &keychain).await;
    let _ = harness.app.apply(refused());
    let Some(Effect::VaultPassword(attempt)) = harness.app.try_system_unlock().pop() else {
        panic!("the one try");
    };
    let cancel = Message::Connections(ConnMsg::VaultCancel);
    harness.send(cancel).await;
    let answer = attempt.run(harness.app.engine().clone()).await;
    harness.send(answer).await;
    assert_eq!(state(&harness), VaultStateKind::Locked);
    assert_eq!(harness.app.info, None, "nothing asks any more");
}

/// The answer of a cancelled dialog does not close the one opened after it.
#[tokio::test]
async fn an_answer_reaches_only_its_own_dialog() {
    let db = Db::open_in_memory().await.expect("db");
    let keychain = Arc::<Fake>::default();
    let (_root, mut harness) = window(&db, &keychain).await;
    let password = SecretParam::from(MASTER);
    let engine = harness.app.engine().clone();
    engine
        .dispatch(Command::CreateVault { password })
        .await
        .expect("vault");
    let mut changes = Vec::new();
    for typed in [MASTER, "another password"] {
        let input = VaultPasswordMsg::Input(Which::Current, SecretString::from(typed));
        for message in [
            VaultPasswordMsg::Cancel,
            VaultPasswordMsg::SystemToggled(true),
            input,
        ] {
            harness.send(Message::VaultPassword(message)).await;
        }
        let mut effects = harness.app.on_vault_password(VaultPasswordMsg::Submit);
        let Some(Effect::VaultPassword(change)) = effects.pop() else {
            panic!("sent");
        };
        changes.push(change);
    }
    let second = changes.pop().expect("two");
    let first = changes.pop().expect("one");
    harness.send(first.run(engine.clone()).await).await;
    assert!(
        harness.app.vault_password.is_some(),
        "the second still runs"
    );
    assert!(!engine.system_unlock_on(), "the first was cancelled");
    harness.send(second.run(engine.clone()).await).await;
    let dialog = harness.app.vault_password.as_ref().expect("asks again");
    assert!(dialog.problem.is_some(), "a wrong password");
    assert!(!engine.system_unlock_on());
}
