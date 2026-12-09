use super::Labeled;

#[test]
fn a_labeled_value_shows_its_text() {
    assert_eq!(Labeled(3_u8, "three".to_owned()).to_string(), "three");
    assert_eq!(
        Labeled(None::<u8>, "none".to_owned()),
        Labeled(None, "none".to_owned())
    );
}
