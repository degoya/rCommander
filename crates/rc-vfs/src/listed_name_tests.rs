use super::safe_listed_name;

#[test]
fn a_name_that_leaves_its_folder_is_no_entry() {
    for name in [
        "", ".", "..", "a/b", "../x", "a\\b", "C:x", "a:b.txt.", "a\nb", "a\0",
    ] {
        assert!(!safe_listed_name(name), "{name:?}");
    }
    for name in ["a", ".profile", "...", "a b", "log:b.txt.", "\u{e4}"] {
        assert!(safe_listed_name(name), "{name:?}");
    }
}
