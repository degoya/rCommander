//! What a plugin's code becomes on its way into the dialog.

use rc_plugin_api::filesystem::Prompt;

use super::{
    Asked, MAX_OPTION_CHARS, MAX_PLUGIN_ANSWER_CHARS, MAX_QUESTION_CHARS, PluginQuestionKind,
    Texts, clean, fill, typed,
};

fn texts(text: &str) -> Texts {
    Texts {
        name: "Demo\u{202e}\n plugin".to_owned(),
        codes: [("code".to_owned(), text.to_owned())].into(),
    }
}

fn prompt(code: &str, params: &[(&str, &str)]) -> Prompt {
    Prompt {
        code: code.to_owned(),
        params: params
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect(),
    }
}

#[test]
fn placeholders_are_filled_in_once() {
    let params = [
        ("a".to_owned(), "{b}".to_owned()),
        ("b".to_owned(), "x\u{200b}\ny".to_owned()),
    ];
    assert_eq!(fill("{a} and {b}", &params), "{b} and x y");
    assert_eq!(fill("{c} {a", &params), "{c} {a");
    assert_eq!(fill("{{a}}", &params), "{{b}}");
    assert_eq!(fill("no placeholder", &params), "no placeholder");
}

#[test]
fn a_text_is_one_line_without_anything_unseen_and_cut() {
    assert_eq!(clean(" a\r\n\n\tb\u{202e}\u{200b}c ", 20), "a bc");
    assert_eq!(clean("abc", 3), "abc");
    assert_eq!(clean("abcd", 3), "abc\u{2026}");
    assert_eq!(clean("\u{2066}\u{feff}", 3), "");
}

#[test]
fn an_unknown_or_empty_text_is_none() {
    let (name, text, _) = texts("\u{202e}").question(&prompt("code", &[]), &Asked::Confirm);
    assert_eq!(name, "Demo plugin");
    assert_eq!(text, None);
    let (_, text, _) = texts("x").question(&prompt("raw-code", &[]), &Asked::Confirm);
    assert_eq!(text, None, "never the raw code");
}

#[test]
fn every_part_has_its_length() {
    let long = "x".repeat(5000);
    let question = prompt("code", &[]);
    let options = vec![question.clone()];
    let (_, text, kind) = texts(&long).question(&question, &Asked::Choice(options));
    let length = |text: &str| text.chars().count();
    assert_eq!(text.map(|text| length(&text)), Some(MAX_QUESTION_CHARS + 1));
    let PluginQuestionKind::Choice { options } = kind else {
        panic!("a choice, got {kind:?}");
    };
    let option = options[0].as_deref().expect("a text");
    assert_eq!(length(option), MAX_OPTION_CHARS + 1);
    assert_eq!(length(&typed(&long)), MAX_PLUGIN_ANSWER_CHARS);
    assert_eq!(typed("a\u{202e}\r\n b"), "a b");
}

#[tokio::test]
async fn the_windows_language_comes_over_english() {
    let locales = tempfile::tempdir().expect("temp dir");
    for (language, codes) in [
        ("en", r#"{"one": "One", "two": "Two"}"#),
        ("de", r#"{"one": "Eins"}"#),
    ] {
        let json = format!(r#"{{"name": "Demo", "description": "A demo.", "codes": {codes}}}"#);
        std::fs::write(locales.path().join(format!("{language}.json")), json).expect("write");
    }
    let texts = Texts::read("Demo", locales.path(), "de").await;
    assert_eq!(texts.codes["one"], "Eins");
    assert_eq!(texts.codes["two"], "Two");
    let texts = Texts::read("Demo", locales.path(), "fr").await;
    assert_eq!(texts.codes["one"], "One");
}
