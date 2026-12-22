use super::ExtractSettings;

#[test]
fn the_defaults_are_total_commanders() {
    let settings = ExtractSettings::default();
    assert!(!settings.own_folder);
    assert!(settings.keep_paths);
    assert_eq!(settings.mask, "*.*");
}
