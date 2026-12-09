use super::{NameRefusal, clean_name, fits, own_name, same_name, unquote, wide};

#[test]
fn a_name_is_trimmed_and_held_to_its_bounds() {
    assert_eq!(clean_name("  Photos ", 8), Ok("Photos".to_owned()));
    assert_eq!(clean_name("   ", 8), Err(NameRefusal::Empty));
    assert_eq!(clean_name("a\tb", 8), Err(NameRefusal::Control));
    assert_eq!(clean_name("nine chars", 8), Err(NameRefusal::TooLong));
    assert_eq!(
        NameRefusal::Empty.reason("a workspace needs a name"),
        "a workspace needs a name"
    );
}

#[test]
fn the_small_rules_hold() {
    assert_eq!(
        unquote(r#" "C:\Program Files\x.exe" "#),
        r"C:\Program Files\x.exe"
    );
    assert_eq!(unquote("plain"), "plain");
    assert!(fits("abc", 3));
    assert!(!fits("abcd", 3));
    assert!(!fits("a\nb", 8));
    assert!(same_name("Photo", "PHOTO"));
    assert_eq!(own_name(r"sub\deeper/file.txt"), "file.txt");
    assert_eq!(wide("ab"), vec![u16::from(b'a'), u16::from(b'b'), 0]);
}
