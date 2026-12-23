//! The reason for a checkout (RC-100-38) as it is kept.

use super::{MAX_CHECKOUT_REASON_CHARS, checked_reason};

#[test]
fn a_reason_is_trimmed_and_bounded() {
    assert_eq!(
        checked_reason("  ticket 4711 ").expect("kept").as_deref(),
        Some("ticket 4711")
    );
    assert_eq!(checked_reason("   ").expect("nothing"), None);
    assert!(checked_reason("two\nlines").is_err());
    assert!(checked_reason(&"x".repeat(MAX_CHECKOUT_REASON_CHARS + 1)).is_err());
    assert!(checked_reason(&"x".repeat(MAX_CHECKOUT_REASON_CHARS)).is_ok());
}
