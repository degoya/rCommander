use std::{sync::Arc, time::Duration};

use super::*;

fn sample(name: &str, bytes: &[u8]) -> Sample {
    Sample {
        name: name.to_owned(),
        unit: 1,
        bytes: Arc::new(bytes.to_vec()),
    }
}

#[tokio::test]
async fn the_fake_answers_by_its_script_and_remembers_what_it_was_asked() {
    let fake = FakeScanner::default()
        .limit(100)
        .answer("locked.zip", Scanned::Unchecked(Reason::Encrypted))
        .silent("slow.bin");
    assert!(!fake.touched());
    // As the engine holds it.
    let scanner: &dyn Scanner = &fake;
    assert_eq!(scanner.info().await.expect("a scanner").limit, 100);
    assert_eq!(scanner.scan(sample("a.txt", b"text")).await, Scanned::Clear);
    assert_eq!(
        scanner.scan(sample("b.txt", &test_pattern())).await,
        Scanned::found("Test-Pattern")
    );
    assert_eq!(
        scanner.scan(sample("locked.zip", b"zip")).await,
        Scanned::Unchecked(Reason::Encrypted)
    );
    assert_eq!(
        scanner.scan(sample("big", &[0; 101])).await,
        Scanned::Unchecked(Reason::TooLarge)
    );
    let slow = scanner.scan(sample("slow.bin", b"slow"));
    assert!(
        tokio::time::timeout(Duration::from_millis(20), slow)
            .await
            .is_err()
    );
    scanner.close().await;
    assert_eq!(fake.closes(), 1);
    let names: Vec<String> = fake.asked().into_iter().map(|asked| asked.name).collect();
    assert_eq!(names, ["a.txt", "b.txt", "locked.zip", "big", "slow.bin"]);
}

#[tokio::test]
async fn a_missing_scanner_checks_nothing() {
    let fake = FakeScanner::missing(Reason::NoScanner);
    assert_eq!(fake.info().await, Err(Reason::NoScanner));
    assert_eq!(
        fake.scan(sample("a.txt", b"text")).await,
        Scanned::Unchecked(Reason::NoScanner)
    );
}
