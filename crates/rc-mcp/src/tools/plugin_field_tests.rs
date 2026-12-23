use rc_engine::columns::{
    ContentCatalogue, ContentFieldInfo, ContentLabel, ContentPluginInfo, FieldType,
};

use super::*;

const ID: &str = "0193d3a0-1111-7abc-8def-0123456789ab";

fn labels(keys: &[&str]) -> Vec<ContentLabel> {
    keys.iter()
        .map(|key| ContentLabel {
            key: (*key).to_owned(),
            label: key.to_uppercase(),
        })
        .collect()
}

fn info(key: &str, kind: FieldType, units: &[&str], choices: &[&str]) -> ContentFieldInfo {
    ContentFieldInfo {
        key: key.to_owned(),
        label: key.to_uppercase(),
        kind,
        units: labels(units),
        choices: labels(choices),
        descending: false,
    }
}

/// A plugin `image` with the fields `width` (px, cm), `colour` (rgb, grey) and `author`.
pub(crate) fn catalogue() -> ContentCatalogue {
    ContentCatalogue {
        plugins: vec![ContentPluginInfo {
            id: ID.to_owned(),
            name: "Image facts".to_owned(),
            version: "1.0.0".to_owned(),
            prefix: "image".to_owned(),
            matching: rc_plugin_host::MatchSection::default(),
            fields: vec![
                info("width", FieldType::Integer, &["px", "cm"], &[]),
                info("colour", FieldType::Choice, &[], &["rgb", "grey"]),
                info("author", FieldType::Text, &[], &[]),
            ],
        }],
    }
}

fn refusal(catalogue: &ContentCatalogue, name: &str) -> serde_json::Value {
    let refused = find(catalogue, name).expect_err("refused");
    assert_eq!(refused.is_error, Some(true));
    let text = refused.content[0].as_text().expect("text");
    serde_json::from_str(&text.text).expect("json")
}

#[test]
fn a_field_is_found_by_its_name_and_a_refusal_names_what_there_is() {
    let catalogue = catalogue();
    let width = PluginField::new(ID, "width", Some("cm")).expect("valid");
    assert_eq!(find(&catalogue, "image.width.cm").ok(), Some(width));
    let refused = refusal(&catalogue, "image.height");
    assert_eq!(refused["code"], "plugin_field_unknown");
    let text = refused["error"].as_str().expect("text");
    assert!(
        text.ends_with("there are image.width.px, image.width.cm, image.colour, image.author"),
        "{text}"
    );
    let none = refusal(&ContentCatalogue::default(), "image.width");
    let text = none["error"].as_str().expect("text");
    assert!(
        text.ends_with("no enabled content plugin offers one"),
        "{text}"
    );
}
