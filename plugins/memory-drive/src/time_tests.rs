use super::rfc3339;

#[test]
fn seconds_become_the_contracts_time() {
    assert_eq!(rfc3339(0), "1970-01-01T00:00:00+00:00");
    assert_eq!(rfc3339(951_782_400), "2000-02-29T00:00:00+00:00");
    assert_eq!(rfc3339(1_763_546_400), "2025-11-19T10:00:00+00:00");
}
