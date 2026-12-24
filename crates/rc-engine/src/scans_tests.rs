use std::{sync::Arc, time::Duration};

use rc_db::Db;
use rc_scan::{
    Reason, Scanned,
    testing::{Asked, FakeScanner},
};
use serde_json::json;
use tempfile::TempDir;

use super::*;
use crate::{
    settings::{SCAN_AFTER_DOWNLOAD_KEY, SCAN_AFTER_EXTRACT_KEY, SETTINGS, SettingSpec},
    test_support::{engine_with_db, headless},
};

/// An engine on a folder with one file, asking `scanner`; the virus check is as delivered.
async fn engine_asking(scanner: FakeScanner) -> (TempDir, Engine, Arc<FakeScanner>) {
    let (root, engine) = engine_with_db(&[("a.txt", "text")]).await;
    let scanner = Arc::new(scanner);
    assert!(engine.use_scanner(Arc::clone(&scanner) as Arc<dyn Scanner>));
    (root, engine, scanner)
}

async fn switch(engine: &Engine, on: bool) {
    engine
        .set_protected_setting(SCAN_ENABLED_KEY, &json!(on))
        .await
        .expect("stored");
}

fn trial(engine: &Engine) -> Option<ScannerTrial> {
    ScanHooks(Arc::downgrade(&engine.inner)).trial()
}

/// Waits until the scanner was asked `times` times.
async fn asked(scanner: &FakeScanner, times: usize) -> Vec<Asked> {
    for _ in 0..1000 {
        if scanner.asked().len() >= times {
            return scanner.asked();
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("asked only {:?}", scanner.asked());
}

#[test]
fn every_code_belongs_to_one_error() {
    let errors = [
        ScanError::Off,
        ScanError::LocalOnly,
        ScanError::NoReport,
        ScanError::ReportExists,
        ScanError::ReportNotLocal,
    ];
    let codes: Vec<&str> = errors.iter().map(ScanError::code).collect();
    assert_eq!(codes, ScanError::ALL_CODES);
}

/// Off without a database, in a new one and in one from before the setting; what stands there and
/// is no switch is off as well. On, the two automatic checks stay off, and nobody was asked.
#[tokio::test]
async fn it_is_off_until_a_person_switches_it_on() {
    let root = tempfile::tempdir().expect("temp dir");
    assert!(!headless(root.path()).await.scan_enabled().await);

    let (_root, engine, scanner) = engine_asking(FakeScanner::default()).await;
    assert!(!engine.scan_enabled().await);
    let db = engine.db().expect("db").clone();
    for unreadable in [json!("yes"), json!(1), json!(null), json!({})] {
        db.set(SCAN_ENABLED_KEY, &unreadable).await.expect("stored");
        assert!(!engine.scan_enabled().await, "{unreadable}");
    }
    switch(&engine, true).await;
    assert!(engine.scan_enabled().await);
    for automatic in [SCAN_AFTER_EXTRACT_KEY, SCAN_AFTER_DOWNLOAD_KEY] {
        assert!(!engine.setting_on(automatic).await, "{automatic}");
    }
    assert!(!scanner.touched(), "switching on asks nobody");
}

/// A database that was used before the setting existed stays as it is: nothing switches it on.
#[tokio::test]
async fn an_older_database_leaves_it_off() {
    let root = tempfile::tempdir().expect("temp dir");
    let db = Db::open_in_memory().await.expect("db");
    db.set("archive.enter_opens", &json!(false))
        .await
        .expect("stored");
    let engine = headless(root.path()).await;
    assert!(engine.attach_db(db));
    assert!(!engine.scan_enabled().await);
}

/// A database file as 0.49 leaves it: every setting it knew is stored, every switch among them on,
/// and none of the virus check. Opened again, the check and its automatic ones are off, for the
/// engine and in the settings, and opening wrote nothing about them.
#[tokio::test]
async fn a_database_with_every_setting_of_0_49_shows_the_check_as_off() {
    let root = tempfile::tempdir().expect("temp dir");
    let file = root.path().join("settings.db");
    let (scans, before): (Vec<&SettingSpec>, Vec<&SettingSpec>) = SETTINGS
        .iter()
        .partition(|spec| spec.key.starts_with("scan."));
    assert_eq!(scans.len(), 5);
    let db = Db::open(&file).await.expect("db");
    for spec in before {
        let value = match spec.default_value() {
            serde_json::Value::Bool(_) => json!(true),
            other => other,
        };
        db.set(spec.key, &value).await.expect("stored");
    }
    db.close().await;

    let db = Db::open(&file).await.expect("opened again");
    let engine = headless(root.path()).await;
    assert!(engine.attach_db(db.clone()));
    let scanner = Arc::new(FakeScanner::default());
    assert!(engine.use_scanner(Arc::clone(&scanner) as Arc<dyn Scanner>));
    assert!(!engine.scan_enabled().await);
    let shown = engine.get_settings(None).await.expect("the settings");
    let crate::Outcome::Settings { settings } = shown else {
        panic!("the settings, not {shown:?}");
    };
    for key in [
        SCAN_ENABLED_KEY,
        SCAN_AFTER_EXTRACT_KEY,
        SCAN_AFTER_DOWNLOAD_KEY,
    ] {
        let row = settings.iter().find(|row| row.key == key);
        assert_eq!(row.expect("a row").value, json!(false), "{key}");
        assert!(!engine.setting_on(key).await, "{key}");
    }
    for spec in scans {
        let stored = db.get::<serde_json::Value>(spec.key).await.expect("reads");
        assert_eq!(stored, None, "{}", spec.key);
    }
    assert!(!scanner.touched());
}

#[tokio::test]
async fn a_trial_wants_the_pattern_reported_and_the_text_not() {
    let harmless = Scanned::found("Everything");
    for (scanner, detects) in [
        (FakeScanner::default(), true),
        (
            FakeScanner::default().answer(PATTERN_NAME, Scanned::Clear),
            false,
        ),
        (FakeScanner::default().answer(TEXT_NAME, harmless), false),
        (
            FakeScanner::default().answer(
                PATTERN_NAME,
                Scanned::Found {
                    name: None,
                    policy: true,
                },
            ),
            false,
        ),
    ] {
        let (_root, engine, scanner) = engine_asking(scanner).await;
        switch(&engine, true).await;
        assert_eq!(trial(&engine), None, "nothing is tried unasked");
        let test = engine.try_scanner().await.expect("tried");
        assert_eq!(test.trial.map(|trial| trial.detects), Some(detects));
        assert_eq!(test.reason, None);
        assert_eq!(trial(&engine), test.trial, "kept for the reports");
        assert_eq!(scanner.asked().len(), 2);
        assert_eq!(scanner.closes(), 1);
    }
}

#[tokio::test]
async fn a_trial_without_an_answer_is_no_result() {
    let unanswered = [
        (FakeScanner::missing(Reason::NoScanner), Reason::NoScanner),
        (
            FakeScanner::default().answer(TEXT_NAME, Scanned::Unchecked(Reason::ScannerTimeout)),
            Reason::ScannerTimeout,
        ),
    ];
    for (scanner, reason) in unanswered {
        let (_root, engine, _scanner) = engine_asking(scanner).await;
        switch(&engine, true).await;
        let test = engine.try_scanner().await.expect("answered");
        assert_eq!((test.trial, test.reason), (None, Some(reason)));
        assert_eq!(trial(&engine), None);
    }
}

/// `scan.enabled` off: the trial asks nobody. Switched off or given another address, what an
/// earlier trial showed no longer holds.
#[tokio::test]
async fn a_trial_holds_until_the_switch_or_the_address_changes() {
    let (_root, engine, scanner) = engine_asking(FakeScanner::default()).await;
    assert_eq!(engine.try_scanner().await, Err(ScanError::Off));
    assert!(!scanner.touched());

    switch(&engine, true).await;
    engine.try_scanner().await.expect("tried");
    assert!(trial(&engine).is_some());
    engine
        .set_protected_setting(SCAN_CLAMD_ADDRESS_KEY, &json!(""))
        .await
        .expect("stored");
    assert_eq!(trial(&engine), None);

    engine.try_scanner().await.expect("tried");
    switch(&engine, false).await;
    switch(&engine, true).await;
    assert_eq!(trial(&engine), None, "not tried since it is on again");
}

/// A scanner that does not answer: switching off ends the trial, which leaves no result, and a new
/// one begins after switching on.
#[tokio::test]
async fn switching_off_ends_a_running_trial() {
    let (_root, engine, scanner) = engine_asking(FakeScanner::default().silent(TEXT_NAME)).await;
    for round in 1..=2 {
        switch(&engine, true).await;
        let running = {
            let engine = engine.clone();
            tokio::spawn(async move { engine.try_scanner().await })
        };
        asked(&scanner, 2 * round).await;
        switch(&engine, false).await;
        assert_eq!(running.await.expect("no panic"), Err(ScanError::Off));
        assert_eq!(trial(&engine), None);
        assert_eq!(scanner.closes(), round);
    }
}
