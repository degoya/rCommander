use super::*;

#[test]
fn signatures_are_old_after_seven_days() {
    let signatures = |built| Signatures {
        number: "27780".to_owned(),
        built,
    };
    let week = OUTDATED.as_secs();
    let now = UNIX_EPOCH + Duration::from_secs(10 * week);
    let at = |seconds: u64| Some(i64::try_from(seconds).expect("fits"));
    assert!(!signatures(at(9 * week)).outdated(now));
    assert!(signatures(at(9 * week - 1)).outdated(now));
    // A date ahead of this computer's clock, and none at all.
    assert!(!signatures(at(11 * week)).outdated(now));
    assert!(!signatures(None).outdated(now));
}

#[test]
fn a_samples_content_stays_out_of_its_debug_text() {
    let sample = Sample {
        name: "a.txt".to_owned(),
        unit: 3,
        bytes: Arc::new(b"canary".to_vec()),
    };
    assert_eq!(
        format!("{sample:?}"),
        "Sample { name: \"a.txt\", unit: 3, bytes: 6 }"
    );
}
