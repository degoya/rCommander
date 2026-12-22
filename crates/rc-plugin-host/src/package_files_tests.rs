use super::read_locales;

#[test]
fn locales_are_lang_json_files_only() {
    let temp = tempfile::tempdir().expect("temp dir");
    std::fs::write(temp.path().join("en.json"), b"{}").expect("en");
    std::fs::write(temp.path().join("de.json"), b"{}").expect("de");
    let locales = read_locales(temp.path()).expect("locales");
    let languages: Vec<&str> = locales.iter().map(|(tag, _)| tag.as_str()).collect();
    assert_eq!(languages, ["de", "en"]);
    std::fs::write(temp.path().join("notes.txt"), b"x").expect("notes");
    assert!(read_locales(temp.path()).is_err());
}
