use super::{rfc3339, unix_seconds};

#[test]
fn times_go_there_and_back() {
    for seconds in [0, 951_782_400, 1_763_546_400, u64::from(u32::MAX)] {
        assert_eq!(unix_seconds(&rfc3339(seconds)), Some(seconds));
    }
    assert_eq!(rfc3339(1_763_546_400), "2025-11-19T10:00:00+00:00");
    assert_eq!(
        unix_seconds("2025-11-19T11:00:00.250+01:00"),
        Some(1_763_546_400)
    );
    assert_eq!(unix_seconds("1969-12-31T23:59:59Z"), None);
    assert_eq!(unix_seconds("yesterday"), None);
}
