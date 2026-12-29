//! Opening the vault through a keychain that lies in the test: once after the start, for a person
//! only, and every failure ends at the master password.

use std::{
    collections::BTreeMap,
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicU32, AtomicU64},
    },
};

use async_trait::async_trait;
use rc_db::Db;
use tempfile::TempDir;

use super::*;
use crate::{
    Command, VaultStateKind as Kind,
    read_guard::as_mcp,
    recover::LockOrRecover as _,
    test_support::{self, engine},
};

const MASTER: &str = "master password one";

/// A keychain that remembers what it was asked and fails on demand.
#[derive(Default)]
struct Fake {
    entries: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
    reads: AtomicU32,
    /// What each call answers instead.
    fails: Mutex<Option<KeychainError>>,
    /// Seconds a read or a write takes.
    slow: AtomicU64,
    /// The entry last written.
    asked: Mutex<String>,
}

impl Fake {
    fn entries(&self) -> BTreeMap<String, Vec<u8>> {
        self.entries.lock_or_recover("fake").clone()
    }

    fn fail(&self, error: Option<KeychainError>) {
        *self.fails.lock_or_recover("fake") = error;
    }

    fn failing(&self) -> Result<(), KeychainError> {
        self.fails.lock_or_recover("fake").map_or(Ok(()), Err)
    }

    async fn wait(&self) {
        let slow = self.slow.load(Ordering::Relaxed);
        if slow > 0 {
            tokio::time::sleep(Duration::from_secs(slow)).await;
        }
    }

    fn reads(&self) -> u32 {
        self.reads.load(Ordering::Relaxed)
    }
}

#[async_trait]
impl Keychain for Fake {
    async fn look(&self) -> Result<(), KeychainError> {
        self.failing()
    }

    async fn store(&self, entry: &str, key: DeviceKey) -> Result<(), KeychainError> {
        *self.asked.lock_or_recover("fake") = entry.to_owned();
        self.failing()?;
        // As the systems' own calls do, it goes on when nobody waits for it any more.
        let (slow, entries) = (self.slow.load(Ordering::Relaxed), Arc::clone(&self.entries));
        let entry = entry.to_owned();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(slow)).await;
            entries.lock_or_recover("fake").insert(entry, key.to_vec());
        })
        .await
        .expect("written");
        Ok(())
    }

    async fn read(&self, entry: &str) -> Result<DeviceKey, KeychainError> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        self.wait().await;
        self.failing()?;
        self.entries()
            .remove(entry)
            .map(DeviceKey::new)
            .ok_or(KeychainError::NotFound)
    }

    async fn delete(&self, entry: &str) -> Result<(), KeychainError> {
        self.failing()?;
        self.entries
            .lock_or_recover("fake")
            .remove(entry)
            .map(drop)
            .ok_or(KeychainError::NotFound)
    }
}

/// A profile's database and keychain; each [`Profile::start`] is one more window on them.
struct Profile {
    dir: TempDir,
    keychain: Arc<Fake>,
}

struct Window {
    engine: Engine,
    db: Db,
    _root: TempDir,
}

impl Profile {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().expect("temp dir"),
            keychain: Arc::default(),
        }
    }

    fn path(&self) -> std::path::PathBuf {
        self.dir.path().join(rc_db::DB_FILE)
    }

    /// An engine with its vault, without the keychain: as `rcommander mcp` runs.
    async fn headless(&self) -> Window {
        window_on(&self.path()).await
    }

    async fn start(&self) -> Window {
        let window = self.headless().await;
        window
            .engine
            .attach_system_unlock(self.keychain.clone())
            .await;
        window
    }

    /// Closes `window` and swaps the staged restore in, as the next start does. What the window still
    /// does in the background may hold the database a moment longer.
    async fn restart_restored(&self, window: Window) {
        let Window { engine, db, _root } = window;
        drop((engine, _root));
        db.close().await;
        for _ in 0..500 {
            if rc_db::apply_pending_restore(&self.path())
                .await
                .is_ok_and(|swapped| swapped)
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the restore was not swapped in");
    }

    /// A vault made, opening through the system switched on, and the window closed.
    async fn switched_on() -> Self {
        let profile = Self::new();
        let window = profile.start().await;
        window
            .run(Command::CreateVault {
                password: MASTER.into(),
            })
            .await;
        window
            .engine
            .switch_system_unlock_on(&MASTER.into())
            .await
            .expect("switched on");
        window.db.close().await;
        profile
    }
}

async fn window_on(path: &Path) -> Window {
    let (root, engine) = engine(&[]).await;
    let db = Db::open(path).await.expect("db");
    engine.attach_db(db.clone());
    engine.attach_vault(test_support::fast_vault(db.clone()).await);
    Window {
        engine,
        db,
        _root: root,
    }
}

impl Window {
    async fn run(&self, command: Command) {
        self.engine.dispatch(command).await.expect("runs");
    }

    fn state(&self) -> Kind {
        self.engine.vault().expect("a vault").status().state
    }

    async fn open(&self) -> SystemOpening {
        self.engine
            .system_attempt()
            .expect("the one try")
            .run()
            .await
    }

    /// Waits until the lock hook has counted `locks`.
    async fn counted(&self, locks: i64) {
        for _ in 0..500 {
            if self.db.vault_locks().await.expect("read") >= locks {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the lock was not counted");
    }
}

#[tokio::test]
async fn off_until_a_person_switches_it_on_with_the_master_password() {
    let profile = Profile::new();
    let window = profile.start().await;
    window
        .run(Command::CreateVault {
            password: MASTER.into(),
        })
        .await;
    let engine = &window.engine;
    assert_eq!(engine.system_unlock_state().await, SystemUnlockState::Off);
    let refused = engine
        .switch_system_unlock_on(&"another password".into())
        .await
        .expect_err("a wrong master password");
    assert_eq!(refused.code(), "vault_wrong_password");
    assert!(profile.keychain.entries().is_empty());
    assert_eq!(engine.system_unlock_state().await, SystemUnlockState::Off);
    assert!(profile.start().await.engine.system_attempt().is_none());
    engine
        .switch_system_unlock_on(&MASTER.into())
        .await
        .expect("switched on");
    assert_eq!(engine.system_unlock_state().await, SystemUnlockState::On);
    assert_eq!(profile.keychain.entries().len(), 1);
    assert!(window.db.system_leftovers().await.expect("read").is_empty());
}

#[tokio::test]
async fn it_opens_the_vault_once_after_the_start() {
    let profile = Profile::switched_on().await;
    let window = profile.start().await;
    let mut events = window.engine.subscribe();
    assert_eq!(window.open().await, SystemOpening::Opened);
    assert_eq!(window.state(), Kind::Unlocked);
    assert_eq!(
        events.try_recv().expect("announced"),
        EngineEvent::VaultUnlocked
    );
    window.run(Command::LockVault).await;
    assert!(
        window.engine.system_attempt().is_none(),
        "locked, it wants the master password"
    );
    assert_eq!(profile.keychain.reads(), 1);
}

#[tokio::test]
async fn a_vault_opened_with_the_master_password_uses_the_try_up() {
    let profile = Profile::switched_on().await;
    let window = profile.start().await;
    window
        .run(Command::UnlockVault {
            password: MASTER.into(),
        })
        .await;
    window.run(Command::LockVault).await;
    assert!(window.engine.system_attempt().is_none());
    assert_eq!(profile.keychain.reads(), 0);
}

/// (d) A window whose vault locked takes the try of every window that already runs; one started
/// after it has its own, as closing and starting rCommander gives.
#[tokio::test]
async fn a_lock_in_one_window_ends_the_try_of_the_others() {
    let profile = Profile::switched_on().await;
    let (one, two) = (profile.start().await, profile.start().await);
    let before = one.db.vault_locks().await.expect("read");
    assert_eq!(one.open().await, SystemOpening::Opened);
    one.run(Command::LockVault).await;
    one.counted(before + 1).await;
    assert_eq!(two.open().await, SystemOpening::Refused);
    assert_eq!(two.state(), Kind::Locked);
    assert_eq!(profile.keychain.reads(), 1, "the second never asked");
    assert_eq!(profile.start().await.open().await, SystemOpening::Opened);
}

/// An MCP call and a run without the window neither open the vault nor see or change anything.
#[tokio::test]
async fn an_agent_and_a_run_without_the_window_get_nothing() {
    let profile = Profile::switched_on().await;
    let window = profile.start().await;
    let engine = window.engine.clone();
    as_mcp(async {
        assert!(engine.system_attempt().is_none());
        assert_eq!(
            engine.system_unlock_state().await,
            SystemUnlockState::Unavailable
        );
        let on = engine.switch_system_unlock_on(&MASTER.into()).await;
        assert_eq!(on.expect_err("refused").code(), "gui_only");
        let off = engine.switch_system_unlock_off().await;
        assert_eq!(off.expect_err("refused").code(), "gui_only");
    })
    .await;
    let settings = serde_json::to_string(
        &engine
            .dispatch(Command::GetSettings { key: None })
            .await
            .expect("settings"),
    )
    .expect("json");
    assert!(!settings.contains("system_unlock"));
    let headless = profile.headless().await;
    assert!(headless.engine.system_attempt().is_none());
    assert_eq!(profile.keychain.reads(), 0);
    assert_eq!(window.state(), Kind::Locked);
    assert_eq!(window.open().await, SystemOpening::Opened, "still there");
}

/// (b) What a plugin reaches - the secrets of its connection, through the engine - finds a locked
/// vault and uses nothing up.
#[tokio::test]
async fn a_secret_read_for_a_plugin_finds_the_vault_locked() {
    let profile = Profile::switched_on().await;
    let window = profile.start().await;
    let refused = window
        .engine
        .vault()
        .expect("a vault")
        .decrypt(
            &rc_vault::FieldRef {
                table: "plugin_connections",
                column: "secret_enc",
                row_id: "1",
            },
            &[0; 41],
        )
        .expect_err("locked");
    assert!(matches!(refused, VaultError::Locked));
    assert_eq!(profile.keychain.reads(), 0);
    let source = crate::secret_sources::wincred::get(&format!(
        "rCommander/vault-unlock/{}",
        profile.keychain.entries().keys().next().expect("an entry")
    ));
    assert_eq!(
        source.expect_err("refused").kind,
        rc_plugin_types::FailureKind::BadData
    );
}

#[tokio::test]
async fn switching_off_a_new_master_password_and_a_restore_delete_both_halves() {
    let profile = Profile::switched_on().await;
    let window = profile.start().await;
    let off = window.engine.switch_system_unlock_off().await;
    assert_eq!(off.expect("off"), SystemUnlockOff::Clean);
    assert!(profile.keychain.entries().is_empty());
    assert_eq!(window.db.system_seal().await.expect("read"), None);
    assert!(profile.start().await.engine.system_attempt().is_none());

    let profile = Profile::switched_on().await;
    let window = profile.start().await;
    window
        .run(Command::ChangeMasterPassword {
            current: MASTER.into(),
            new: "master password two".into(),
        })
        .await;
    assert!(!window.engine.system_unlock_on());
    assert!(profile.keychain.entries().is_empty());
    assert!(profile.start().await.engine.system_attempt().is_none());

    let profile = Profile::switched_on().await;
    let window = profile.start().await;
    let backup = profile.dir.path().join("backup.db");
    window.db.backup_to(&backup, false).await.expect("backup");
    window
        .run(Command::RestoreDatabase {
            path: backup.display().to_string(),
        })
        .await;
    assert!(profile.keychain.entries().is_empty());
    profile.restart_restored(window).await;
    let restored = profile.headless().await;
    assert_eq!(restored.db.system_seal().await.expect("read"), None);
}

#[path = "system_unlock/failure_tests.rs"]
mod failures;
#[path = "system_unlock/lock_tests.rs"]
mod lock_tests;
