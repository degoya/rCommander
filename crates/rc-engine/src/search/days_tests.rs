use super::*;

#[test]
fn a_day_is_its_first_and_its_last_second() {
    let first = day_first_second("2026-03-10").expect("a day");
    let last = day_last_second("2026-03-10").expect("a day");
    assert_eq!(last - first, 24 * 60 * 60 - 1);
    assert_eq!(day_first_second("2026-03-11"), Some(last + 1));
    assert_eq!(day_beginning_at(first).as_deref(), Some("2026-03-10"));
    assert_eq!(day_ending_at(last).as_deref(), Some("2026-03-10"));
    assert_eq!(day_first_second(" 2026-03-10 "), Some(first));
}

#[test]
fn a_moment_within_a_day_is_no_day() {
    let first = day_first_second("2026-03-10").expect("a day");
    assert_eq!(day_beginning_at(first + 60), None);
    assert_eq!(day_ending_at(first), None);
    assert_eq!(day_beginning_at(u64::MAX), None);
}

#[test]
fn a_text_that_is_no_day_is_refused() {
    for text in ["", "yesterday", "2026-02-30", "2026-13-01", "1901-01-01"] {
        assert_eq!(day_first_second(text), None, "{text}");
        assert_eq!(day_last_second(text), None, "{text}");
    }
}
