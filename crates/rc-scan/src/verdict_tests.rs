use std::collections::HashSet;

use super::*;

#[test]
fn every_reason_has_one_code_and_serde_writes_it() {
    let codes: HashSet<_> = Reason::ALL.iter().map(|reason| reason.code()).collect();
    assert_eq!(codes.len(), Reason::ALL.len());
    for reason in Reason::ALL {
        let written = serde_json::to_string(&reason).expect("serializes");
        assert_eq!(written, format!("\"{}\"", reason.code()));
        let read: Reason = serde_json::from_str(&written).expect("deserializes");
        assert_eq!(read, reason);
    }
}

#[test]
fn a_findings_name_is_fit_to_show() {
    let name = |text: &str| match Scanned::found(text) {
        Scanned::Found { name, policy } => {
            assert!(!policy);
            name
        }
        other => panic!("no finding: {other:?}"),
    };
    assert_eq!(
        name(" Win.Test.EICAR_HDB-1 "),
        Some("Win.Test.EICAR_HDB-1".to_owned())
    );
    assert_eq!(
        name("a\u{1b}[2Jb\u{202e}c\u{200b}d\ne"),
        Some("a\u{fffd}[2Jb\u{fffd}c\u{fffd}d\u{fffd}e".to_owned())
    );
    assert_eq!(name("  "), None);
    let long = name(&"x".repeat(5000)).expect("a name");
    assert_eq!(long.chars().count(), MAX_FINDING);
}
