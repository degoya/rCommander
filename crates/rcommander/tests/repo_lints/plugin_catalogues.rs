//! Guards the bundled plugins' translations (RC-110-85): every plugin under `plugins/` (a folder
//! with a `manifest.toml`) ships `locales/en.json` and the three catalogues the app has beside
//! it - `de.json`, `fr.json`, `es.json` - and no other; each translation has English's `name`,
//! `description` and `codes`, each once, with the same `{placeholders}` and no empty text. The
//! SDK's examples under `sdk/examples/` are held to the same (RC-130-17): they show how it is done.
//!
//! The host asks a plugin for `en.json` only (`rc-plugin-host/src/locales.rs`), since a
//! third-party plugin may speak only English; the plugins rCommander ships speak every language
//! it does, or a German window shows an English viewer's name, settings and errors.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use serde::Deserialize;

use crate::{
    catalogues::{Entries, TRANSLATIONS, faults},
    workspace_root,
};

/// The catalogue every plugin ships and the others are compared with.
const ENGLISH: &str = "en";

/// One plugin catalogue, as the host reads it, its codes in file order.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalogue {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    codes: Option<Entries>,
}

/// A plugin catalogue as the entries `catalogues::faults` compares: `name`, `description` and
/// every code under its own key.
pub(crate) fn entries(text: &str) -> Result<Vec<(String, String)>, String> {
    let catalogue: Catalogue = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let mut entries = Vec::new();
    for (key, value) in [
        ("name", catalogue.name),
        ("description", catalogue.description),
    ] {
        if let Some(value) = value {
            entries.push((key.to_owned(), value));
        }
    }
    entries.extend(catalogue.codes.map(|codes| codes.0).unwrap_or_default());
    Ok(entries)
}

/// What is wrong with the catalogues of `plugin`, given as language to file text.
fn plugin_faults(plugin: &str, files: &BTreeMap<String, String>) -> Vec<String> {
    let mut found = Vec::new();
    let shipped: Vec<&str> = files.keys().map(String::as_str).collect();
    let mut wanted: Vec<&str> = std::iter::once(ENGLISH)
        .chain(TRANSLATIONS.iter().copied())
        .collect();
    wanted.sort_unstable();
    if shipped != wanted {
        found.push(format!(
            "{plugin}: locales/ holds {shipped:?}, a bundled plugin ships {wanted:?}"
        ));
    }
    let Some(english) = files.get(ENGLISH) else {
        return found;
    };
    let english = match entries(english) {
        Ok(english) => english,
        Err(error) => {
            found.push(format!("{plugin}/locales/{ENGLISH}.json: {error}"));
            return found;
        }
    };
    for lang in TRANSLATIONS {
        let Some(text) = files.get(*lang) else {
            continue;
        };
        let name = format!("{plugin}/locales/{lang}.json");
        match entries(text) {
            Ok(other) => found.extend(faults(&name, &english, &other)),
            Err(error) => found.push(format!("{name}: {error}")),
        }
    }
    found
}

/// The `locales/<lang>.json` files of the plugin in `directory`, language to text.
fn catalogues(directory: &Path) -> BTreeMap<String, String> {
    let Ok(entries) = std::fs::read_dir(directory.join("locales")) else {
        return BTreeMap::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let lang = name.strip_suffix(".json")?.to_owned();
            let text = std::fs::read_to_string(entry.path()).unwrap_or_else(|error| {
                panic!("{} is not readable: {error}", entry.path().display())
            });
            Some((lang, text))
        })
        .collect()
}

/// The folders of the bundled plugins and of the SDK's examples, those with a manifest.
pub(crate) fn plugin_directories(root: &Path) -> Vec<PathBuf> {
    let mut directories = Vec::new();
    for parent in ["plugins", "sdk/examples"] {
        let before = directories.len();
        directories.extend(
            std::fs::read_dir(root.join(parent))
                .unwrap_or_else(|error| panic!("{parent}/ is not readable: {error}"))
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.join("manifest.toml").is_file()),
        );
        assert!(
            directories.len() > before,
            "no plugin found under {parent}/"
        );
    }
    directories.sort();
    directories
}

#[test]
fn every_bundled_plugin_and_example_ships_every_catalogue() {
    let directories = plugin_directories(&workspace_root());
    let found: Vec<String> = directories
        .iter()
        .flat_map(|directory| {
            let plugin = directory
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            plugin_faults(&plugin, &catalogues(directory))
        })
        .collect();
    assert!(
        found.is_empty(),
        "the plugins' catalogues are not whole:\n{}",
        found.join("\n")
    );
}

/// The lint fails on what it is for: a catalogue missing, a code missing, a placeholder lost and
/// a file the host would refuse.
#[test]
fn the_plugin_lint_reports_every_kind_of_fault() {
    fn catalogue(lang: &str, codes: &str) -> (String, String) {
        let text = format!(r#"{{"name": "X viewer ({lang})", "codes": {{{codes}}}}}"#);
        (lang.to_owned(), text)
    }
    let whole = r#""x.setting.encoding": "Encoding", "x.too_large": "Over {limit}.""#;
    let good: BTreeMap<String, String> = ["en", "de", "fr", "es"]
        .into_iter()
        .map(|lang| catalogue(lang, whole))
        .collect();
    assert!(plugin_faults("x-viewer", &good).is_empty());
    let bad: BTreeMap<String, String> = [
        catalogue("en", whole),
        catalogue("de", r#""x.too_large": "Too large.""#),
        (
            "fr".to_owned(),
            r#"{"name": "X viewer (fr)", "title": "X"}"#.to_owned(),
        ),
    ]
    .into_iter()
    .collect();
    let found = plugin_faults("x-viewer", &bad);
    assert_eq!(found.len(), 4, "{found:#?}");
    assert_eq!(
        found[..3],
        [
            r#"x-viewer: locales/ holds ["de", "en", "fr"], a bundled plugin ships ["de", "en", "es", "fr"]"#,
            "x-viewer/locales/de.json: 1 keys missing (en.json has them): x.setting.encoding",
            "x-viewer/locales/de.json: 1 placeholders differ from en.json: x.too_large",
        ]
    );
    assert!(
        found[3].starts_with("x-viewer/locales/fr.json: unknown field `title`"),
        "{}",
        found[3]
    );
}

/// The keys of a manifest's own settings (`[[settings]]`) as the codes of their labels,
/// `<id>.setting.<key>`.
fn setting_labels(manifest: &str) -> Vec<String> {
    let (mut id, mut section, mut keys) = ("", "", Vec::new());
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            section = line;
        } else if let Some((name, value)) = line.split_once('=') {
            let value = value.trim().trim_matches('"');
            match (section, name.trim()) {
                ("", "id") => id = value,
                ("[[settings]]", "key") => keys.push(value),
                _ => {}
            }
        }
    }
    keys.into_iter()
        .map(|key| format!("{id}.setting.{key}"))
        .collect()
}

/// RC-130-50: the settings page shows a plugin's setting by its label; without one the raw key
/// stands there. The other languages have English's codes, so `en.json` is enough to look at.
#[test]
fn every_setting_of_a_bundled_plugin_has_a_label() {
    let sample = "id = \"x\"\n[metadata]\nkey = \"no\"\n[[settings]]\nkey = \"encoding\"\n";
    assert_eq!(setting_labels(sample), ["x.setting.encoding"]);
    let mut missing = Vec::new();
    for directory in plugin_directories(&workspace_root()) {
        let manifest = std::fs::read_to_string(directory.join("manifest.toml"))
            .unwrap_or_else(|error| panic!("{}: {error}", directory.display()));
        let catalogues = catalogues(&directory);
        let english = catalogues.get(ENGLISH).map(|text| entries(text));
        let Some(Ok(english)) = english else {
            panic!("{}: no readable {ENGLISH}.json", directory.display());
        };
        missing.extend(
            setting_labels(&manifest)
                .into_iter()
                .filter(|label| !english.iter().any(|(code, _)| code == label))
                .map(|label| format!("{}: {label}", directory.display())),
        );
    }
    assert!(
        missing.is_empty(),
        "settings without a label in en.json:\n{}",
        missing.join("\n")
    );
}
