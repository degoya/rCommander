//! A keychain that refuses, lies or says nothing: the master password is asked for, and no entry is
//! forgotten.

use super::*;

#[tokio::test]
async fn a_keychain_that_fails_while_switching_on_leaves_it_off() {
    let profile = Profile::new();
    let window = profile.start().await;
    window
        .run(Command::CreateVault {
            password: MASTER.into(),
        })
        .await;
    profile.keychain.fail(Some(KeychainError::Refused));
    let refused = window
        .engine
        .switch_system_unlock_on(&MASTER.into())
        .await
        .expect_err("refused");
    assert_eq!(refused.code(), "keychain_refused");
    assert_eq!(window.db.system_seal().await.expect("read"), None);
    profile.keychain.fail(Some(KeychainError::Unavailable));
    assert_eq!(
        window.engine.system_unlock_state().await,
        SystemUnlockState::Unavailable
    );
}

/// Every failure ends at the master password; only halves that do not fit switch it off.
#[tokio::test]
async fn every_failure_ends_at_the_master_password() {
    for error in [
        KeychainError::Unavailable,
        KeychainError::Refused,
        KeychainError::Failed(5),
    ] {
        let profile = Profile::switched_on().await;
        let window = profile.start().await;
        profile.keychain.fail(Some(error));
        assert_eq!(window.open().await, SystemOpening::Refused, "{error}");
        assert_eq!(window.state(), Kind::Locked);
        assert!(window.engine.system_attempt().is_none(), "one try");
        assert!(window.db.system_seal().await.expect("read").is_some());
        window
            .run(Command::UnlockVault {
                password: MASTER.into(),
            })
            .await;
    }
    // The entry gone, and one that holds another key.
    for wrong in [None, Some(vec![7; 32]), Some(vec![7; 3])] {
        let profile = Profile::switched_on().await;
        let window = profile.start().await;
        {
            let mut entries = profile.keychain.entries.lock_or_recover("fake");
            let entry = entries.keys().next().expect("an entry").clone();
            match wrong {
                Some(key) => entries.insert(entry, key),
                None => entries.remove(&entry),
            };
        }
        assert_eq!(window.open().await, SystemOpening::SwitchedOff);
        assert_eq!(window.state(), Kind::Locked);
        assert!(!window.engine.system_unlock_on());
        assert_eq!(window.db.system_seal().await.expect("read"), None);
    }
}

#[tokio::test]
async fn a_keychain_that_does_not_answer_is_given_up() {
    let profile = Profile::switched_on().await;
    let window = profile.start().await;
    profile.keychain.slow.store(3600, Ordering::Relaxed);
    assert_eq!(window.open().await, SystemOpening::Refused);
    assert_eq!(window.state(), Kind::Locked);
    assert!(window.engine.system_unlock_on(), "it stays on");
}

/// Written or not, nobody knows: the entry stays noted, and goes at a later start.
#[tokio::test]
async fn an_entry_written_without_an_answer_stays_noted() {
    let profile = Profile::new();
    let window = profile.start().await;
    let create = Command::CreateVault {
        password: MASTER.into(),
    };
    window.run(create).await;
    // Longer than the engine waits.
    profile.keychain.slow.store(2, Ordering::Relaxed);
    let refused = window.engine.switch_system_unlock_on(&MASTER.into()).await;
    assert_eq!(refused.expect_err("refused").code(), "keychain_refused");
    assert!(!window.engine.system_unlock_on());
    assert!(
        window.db.system_leftovers().await.expect("read").is_empty(),
        "not due yet"
    );
    for _ in 0..500 {
        if !profile.keychain.entries().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let entry = profile.keychain.asked.lock_or_recover("fake").clone();
    assert!(
        profile.keychain.entries().contains_key(&entry),
        "written late"
    );
    window.db.system_entry_due(&entry).await.expect("due");
    let _next = profile.start().await;
    for _ in 0..500 {
        if profile.keychain.entries().is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the entry stayed");
}

/// (c) An entry the keychain keeps is tried again at the next start.
#[tokio::test]
async fn an_entry_that_could_not_be_deleted_goes_at_the_next_start() {
    let profile = Profile::switched_on().await;
    let window = profile.start().await;
    profile.keychain.fail(Some(KeychainError::Refused));
    let off = window.engine.switch_system_unlock_off().await;
    assert_eq!(off.expect("off"), SystemUnlockOff::EntryLeft);
    assert_eq!(window.db.system_seal().await.expect("read"), None);
    assert_eq!(profile.keychain.entries().len(), 1);
    profile.keychain.fail(None);
    let next = profile.start().await;
    for _ in 0..500 {
        if next.db.system_leftovers().await.expect("read").is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(profile.keychain.entries().is_empty());
    assert!(next.db.system_leftovers().await.expect("read").is_empty());
}

/// (c) The keychain refuses while a restore is prepared: the entry goes once the restored database
/// starts.
#[tokio::test]
async fn a_restore_forgets_no_entry_the_keychain_kept() {
    let profile = Profile::switched_on().await;
    let window = profile.start().await;
    let backup = profile.dir.path().join("backup.db");
    window.db.backup_to(&backup, false).await.expect("backup");
    profile.keychain.fail(Some(KeychainError::Refused));
    let path = backup.display().to_string();
    window.run(Command::RestoreDatabase { path }).await;
    assert_eq!(profile.keychain.entries().len(), 1);
    profile.restart_restored(window).await;
    profile.keychain.fail(None);
    let restored = profile.start().await;
    assert!(!restored.engine.system_unlock_on());
    for _ in 0..500 {
        if profile.keychain.entries().is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the entry stayed");
}
