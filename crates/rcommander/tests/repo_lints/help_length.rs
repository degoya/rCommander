//! Help texts stay short (RC-130-77): a text whose key ends in `.help` has at most [`ENGLISH`]
//! words in `en.json` and [`TRANSLATED`] in the other catalogues, which need more words for the
//! same statement. It stands under its field all the time, so it says the usual thing and one
//! consequence or limit; the rest belongs into the handbook. What protects from harm - data
//! loss, security, what leaves the computer - may take more words, with its reason in
//! [`LONGER`].

use crate::{
    catalogues::{self, TRANSLATIONS},
    workspace_root,
};

/// The most words of an English help text.
const ENGLISH: usize = 30;

/// The most words of a translated one.
const TRANSLATED: usize = 35;

/// Keys whose text may be longer, each with the harm its extra words protect from.
const LONGER: &[(&str, &str)] = &[];

/// The words of `text`: what stands between spaces and holds a letter or a digit. French sets
/// its punctuation behind a no-break space, which makes no word of it.
fn words(text: &str) -> usize {
    text.split_whitespace()
        .filter(|word| word.contains(char::is_alphanumeric))
        .count()
}

/// The help texts of `entries` with more than `most` words, without those on `longer`.
fn faults(
    name: &str,
    most: usize,
    longer: &[(&str, &str)],
    entries: &[(String, String)],
) -> Vec<String> {
    entries
        .iter()
        .filter(|(key, _)| key.ends_with(".help"))
        .filter(|(key, _)| !longer.iter().any(|(listed, _)| listed == key))
        .map(|(key, text)| (key, words(text)))
        .filter(|(_, count)| *count > most)
        .map(|(key, count)| format!("{name}.json {key}: {count} words, at most {most}"))
        .collect()
}

/// Every help text of every catalogue keeps to its length.
#[test]
fn help_texts_are_short() {
    let root = workspace_root();
    let english = catalogues::entries(&root, "en");
    let helps = english.iter().filter(|(key, _)| key.ends_with(".help"));
    assert!(helps.count() > 200, "expected to read the settings' texts");
    for (key, reason) in LONGER {
        assert!(english.iter().any(|(known, _)| known == key), "{key}");
        assert!(!reason.is_empty(), "{key} has no reason");
    }

    let mut found = faults("en", ENGLISH, LONGER, &english);
    for lang in TRANSLATIONS {
        let entries = catalogues::entries(&root, lang);
        found.extend(faults(lang, TRANSLATED, LONGER, &entries));
    }
    assert!(
        found.is_empty(),
        "{} help texts are too long (RC-130-77); say the usual thing and one limit, and put the \
         rest into the handbook:\n{}",
        found.len(),
        found.join("\n")
    );
}

/// A long help text is caught; a listed one, another kind of text and French punctuation behind
/// its no-break space are not.
#[test]
fn a_long_help_text_is_caught() {
    assert_eq!(words("On: d: opens it (F3)."), 5);
    assert_eq!(words("Activ\u{e9}\u{a0}: oui\u{202f}; non"), 3);

    let long = "word ".repeat(4);
    let entries = [
        ("setting.a.help".to_owned(), long.clone()),
        ("setting.b.help".to_owned(), long.clone()),
        ("setting.c.help".to_owned(), "three words only".to_owned()),
        ("setting.a".to_owned(), long),
    ];
    assert_eq!(
        faults("en", 3, &[("setting.b.help", "a warning")], &entries),
        ["en.json setting.a.help: 4 words, at most 3"]
    );
}
