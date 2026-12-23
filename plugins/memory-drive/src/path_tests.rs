use super::{prefix, split, valid_name};

#[test]
fn a_path_is_its_folder_and_its_name() {
    assert_eq!(split("/a"), Some(("/", "a")));
    assert_eq!(split("/a/b c"), Some(("/a", "b c")));
    assert_eq!(split("/"), None);
    assert_eq!(split("/a/"), None);
    assert_eq!(split("a"), None);
    assert_eq!(prefix("/"), "/");
    assert_eq!(prefix("/a"), "/a/");
}

#[test]
fn names_that_mean_something_else_are_refused() {
    for name in ["", ".", "..", "a/b", "a\\b", "a\nb", "\u{0}"] {
        assert!(!valid_name(name), "{name:?}");
    }
    for name in ["a", "...", ".hidden", "a b.txt", "\u{65e5}\u{672c}"] {
        assert!(valid_name(name), "{name:?}");
    }
    assert!(valid_name(&"x".repeat(255)));
    assert!(!valid_name(&"x".repeat(256)));
}
