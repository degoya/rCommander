use serde_json::json;

use super::ROW_SPACING_KEY;
use crate::settings::{SETTINGS, SettingPage, is_protected, setting};

#[test]
fn the_row_spacing_is_off_by_default_and_held_to_its_range() {
    let spacing = setting(ROW_SPACING_KEY).expect("a setting");
    assert_eq!(spacing.default_value(), json!(0));
    assert_eq!(spacing.page, SettingPage::Appearance);
    assert!(!is_protected(ROW_SPACING_KEY), "an agent may change it");
    assert_eq!(spacing.check(&json!(0)), Ok(json!(0)));
    assert_eq!(spacing.check(&json!(12)), Ok(json!(12)));
    assert!(spacing.check(&json!(-1)).is_err());
    assert!(spacing.check(&json!(13)).is_err());
    assert!(spacing.check(&json!("4")).is_err());
    assert!(spacing.check(&json!(true)).is_err());
}

#[test]
fn the_row_spacing_is_listed_once() {
    let rows = SETTINGS.iter().filter(|spec| spec.key == ROW_SPACING_KEY);
    assert_eq!(rows.count(), 1);
}
