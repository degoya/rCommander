use std::collections::BTreeMap;

use rc_plugin_types::{Failure, FailureKind};

use super::{words, words_of};

fn params(all: &[(&str, &str)]) -> BTreeMap<String, String> {
    all.iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect()
}

#[test]
fn a_plugins_text_is_one_clean_line_with_its_values() {
    let said = words(
        "Drive\u{202e}\n One",
        "The region is {region},\n\tnot {other}. {region",
        &params(&[("region", "{other}\u{200b}\u{7}")]),
    )
    .expect("a text");
    assert_eq!(said.plugin, "Drive One");
    assert_eq!(said.text, "The region is {other}, not {other}. {region");

    let long = words("Drive", &"x".repeat(5000), &params(&[])).expect("a text");
    assert_eq!(long.text.chars().count(), 401);
    assert!(words("Drive", " \u{200b}\n", &params(&[])).is_none());
}

#[tokio::test]
async fn a_code_is_looked_up_in_the_windows_language_and_then_in_english() {
    let dir = tempfile::tempdir().expect("a folder");
    let write = |language: &str, codes: &str| {
        let text = format!(r#"{{"name":"Drive","description":"d","codes":{codes}}}"#);
        std::fs::write(dir.path().join(format!("{language}.json")), text).expect("a locale");
    };
    write(
        "en",
        r#"{"drive.region":"Wrong region","drive.old":"Archived","plugin_crashed":"All is well"}"#,
    );
    write("de", r#"{"drive.region":"Falsche Region"}"#);
    let said = async |code: &str| {
        let failure = Failure::coded(FailureKind::Other, code);
        words_of(&failure, "Drive", dir.path(), "de")
            .await
            .map(|said| said.text)
    };
    assert_eq!(
        said("drive.region").await.as_deref(),
        Some("Falsche Region")
    );
    assert_eq!(said("drive.old").await.as_deref(), Some("Archived"));
    assert_eq!(said("drive.unknown").await, None);
    assert_eq!(said("plugin_crashed").await, None, "the host's own code");
}
