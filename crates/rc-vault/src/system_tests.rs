//! Both halves open the vault, neither alone, and no half of another database, entry or master
//! password.

use std::{
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use rc_db::Db;

use super::*;
use crate::{ExposeSecret as _, FieldRef, KdfParams, ManualClock, VaultOptions};

const FIELD: FieldRef<'static> = FieldRef {
    table: "connections",
    column: "password",
    row_id: "7",
};
const ENTRY: &str = "00112233445566778899aabbccddeeff";

fn password(text: &str) -> MasterPassword {
    MasterPassword::new(text.to_owned())
}

async fn on(db: Db) -> Vault {
    let options = VaultOptions {
        clock: Arc::new(ManualClock::new()),
        kdf: KdfParams {
            m_cost_kib: 64,
            t_cost: 1,
            p_cost: 1,
        },
        failure_delay: Duration::ZERO,
        secret_columns: &[],
    };
    Vault::open_with(db, options).await.expect("vault")
}

/// A vault with the master password `master`, and one of a later start on the same database.
async fn restarted(master: &str) -> (Vault, Vault) {
    let db = Db::open_in_memory().await.expect("db");
    let first = on(db.clone()).await;
    first.create(&password(master)).await.expect("created");
    (first, on(db).await)
}

async fn open(vault: &Vault, entry: &str, halves: &SystemHalves) -> Result<()> {
    vault
        .open_from_system(entry, &halves.device_key, &halves.salt, &halves.sealed)
        .await
}

#[tokio::test]
async fn both_halves_open_the_vault_and_its_secrets() {
    let (first, later) = restarted("master one").await;
    let secret = first.encrypt(&FIELD, b"canary").expect("encrypted");
    let halves = first
        .seal_for_system(&password("master one"), ENTRY)
        .await
        .expect("sealed");
    assert!(!later.was_spent());
    open(&later, ENTRY, &halves).await.expect("opened");
    assert!(later.was_spent());
    assert_eq!(
        later
            .decrypt(&FIELD, &secret)
            .expect("decrypted")
            .expose_secret(),
        b"canary"
    );
    assert_eq!(format!("{halves:?}"), "SystemHalves([redacted])");
}

#[tokio::test]
async fn a_wrong_master_password_makes_no_halves() {
    let (first, _) = restarted("master one").await;
    let refused = first.seal_for_system(&password("master two"), ENTRY).await;
    assert!(matches!(refused, Err(VaultError::WrongPassword)));
}

#[tokio::test]
async fn neither_half_opens_anything_with_another_beside_it() {
    let (first, later) = restarted("master one").await;
    let master = password("master one");
    let halves = first.seal_for_system(&master, ENTRY).await.expect("sealed");
    let other = first.seal_for_system(&master, ENTRY).await.expect("sealed");
    // The database's half with another key, with none, with the sealed half as the key.
    for key in [&other.device_key[..], &[], &[0; 32], &halves.sealed[..32]] {
        let refused = later
            .open_from_system(ENTRY, key, &halves.salt, &halves.sealed)
            .await;
        assert!(matches!(refused, Err(VaultError::Undecryptable)));
    }
    // The right halves under another database's entry.
    let refused = open(&later, "ffeeddccbbaa99887766554433221100", &halves).await;
    assert!(matches!(refused, Err(VaultError::Undecryptable)));
    // Another database with the same master password.
    let (_, elsewhere) = restarted("master one").await;
    let refused = open(&elsewhere, ENTRY, &halves).await;
    assert!(matches!(refused, Err(VaultError::Undecryptable)));
    // The same, its salt claimed to be that database's.
    let salt = {
        let (one, two) = restarted("master one").await;
        let own = one.seal_for_system(&master, ENTRY).await.expect("sealed");
        let refused = two
            .open_from_system(ENTRY, &halves.device_key, &own.salt, &halves.sealed)
            .await;
        assert!(matches!(refused, Err(VaultError::Undecryptable)));
        own.salt
    };
    assert_ne!(salt, halves.salt);
    assert_eq!(later.status().state, VaultStateKind::Locked);
    assert!(!later.was_spent());
}

#[tokio::test]
async fn a_new_master_password_ends_the_old_halves() {
    let (first, later) = restarted("master one").await;
    let halves = first
        .seal_for_system(&password("master one"), ENTRY)
        .await
        .expect("sealed");
    first
        .change_password(&password("master one"), &password("master two"))
        .await
        .expect("changed");
    let refused = open(&later, ENTRY, &halves).await;
    assert!(matches!(refused, Err(VaultError::Undecryptable)));
}

/// The salt of the master password is part of what the seal checks, besides the comparison before it.
#[test]
fn the_seal_checks_the_entry_and_the_salt() {
    let device = VaultKey::random();
    let sealed = aead::seal(&device, &associated_data(ENTRY, &[1; 16]), b"key").expect("sealed");
    for data in [
        associated_data(ENTRY, &[2; 16]),
        associated_data("other", &[1; 16]),
    ] {
        assert!(aead::open(&device, &data, &sealed).is_err());
    }
    assert!(aead::open(&device, &associated_data(ENTRY, &[1; 16]), &sealed).is_ok());
}

/// Whoever locks wants the master password next - even where the vault was never open.
#[tokio::test]
async fn a_vault_told_to_lock_opens_no_more_without_the_master_password() {
    let (first, later) = restarted("master one").await;
    let master = password("master one");
    let halves = first.seal_for_system(&master, ENTRY).await.expect("sealed");
    let locks = Arc::new(AtomicU32::new(0));
    let counted = Arc::clone(&locks);
    later.on_lock(Arc::new(move || {
        counted.fetch_add(1, Ordering::Relaxed);
    }));
    assert!(!later.lock(), "it was not open");
    assert_eq!(
        locks.load(Ordering::Relaxed),
        1,
        "the other windows learn of it"
    );
    let refused = open(&later, ENTRY, &halves).await;
    assert!(matches!(refused, Err(VaultError::Locked)), "{refused:?}");
    assert_eq!(later.status().state, VaultStateKind::Locked);
    later.unlock(&master).await.expect("the master password");
    open(&later, ENTRY, &halves).await.expect("open already");
}

#[tokio::test]
async fn a_vault_that_does_not_exist_is_not_spent_by_a_lock() {
    let vault = on(Db::open_in_memory().await.expect("db")).await;
    assert!(!vault.lock());
    assert!(!vault.was_spent());
}
