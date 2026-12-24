use rc_engine::{EngineError, RenameError, ScanReason};
use rc_ops::OpsError;

use super::named;
use crate::app::scan::texts;

/// A rename mask's collision and chain name their entries in the status line (RC-110-04); other
/// refusals keep the text of their code.
#[test]
fn a_mask_refusal_names_its_entries() {
    let collision = EngineError::Rename(RenameError::MaskCollision {
        first: "a.txt".into(),
        second: "b.txt".into(),
        name: "x.txt".into(),
    });
    let text = named(&collision).expect("a message");
    assert!(
        text.contains("a.txt") && text.contains("b.txt") && text.contains("x.txt"),
        "{text}"
    );
    assert!(!text.contains('{'), "every placeholder filled: {text}");
    let chain = EngineError::Rename(RenameError::MaskChain {
        entry: "a1.txt".into(),
        name: "b1.txt".into(),
    });
    let text = named(&chain).expect("a message");
    assert!(text.contains("a1.txt") && text.contains("b1.txt"), "{text}");
    assert_eq!(
        named(&EngineError::Rename(RenameError::MaskIntoArchive)),
        None
    );
    assert_eq!(named(&EngineError::Cancelled), None);
}

/// A check that does not start says why the scanner could not be asked, each reason in its own
/// words: only where none is there does it say that none answers (RC-130-63).
#[test]
fn a_check_that_does_not_start_says_why() {
    let mut said = Vec::new();
    for reason in [
        ScanReason::NoScanner,
        ScanReason::ScannerRefused,
        ScanReason::ScannerTimeout,
        ScanReason::ScannerAnswer,
    ] {
        let text = named(&EngineError::Ops(OpsError::ScanNoScanner { reason })).expect("a text");
        assert!(text.contains(texts::reason(reason)), "{text}");
        assert!(!said.contains(&text), "{text} twice");
        said.push(text);
    }
}
