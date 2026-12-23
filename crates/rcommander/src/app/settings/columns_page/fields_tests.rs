use rc_engine::{
    PluginField,
    columns::{ContentFieldInfo, ContentLabel, ContentPluginInfo},
};

use super::*;

const ID: &str = "0193d3a0-1111-7abc-8def-0123456789ab";

fn info(key: &str, name: &str, kind: FieldType, units: &[&str]) -> ContentFieldInfo {
    ContentFieldInfo {
        key: key.to_owned(),
        label: name.to_owned(),
        kind,
        units: units
            .iter()
            .map(|unit| ContentLabel {
                key: (*unit).to_owned(),
                label: (*unit).to_owned(),
            })
            .collect(),
        choices: Vec::new(),
        descending: false,
    }
}

fn plugins() -> ContentCatalogue {
    ContentCatalogue {
        plugins: vec![ContentPluginInfo {
            id: ID.to_owned(),
            name: "Image facts".to_owned(),
            version: "1.0.0".to_owned(),
            prefix: "image".to_owned(),
            matching: rc_plugin_host::MatchSection::default(),
            fields: vec![
                info("width", "Width", FieldType::Integer, &["px", "cm"]),
                info("author", "Author", FieldType::Text, &[]),
            ],
        }],
    }
}

fn plugin_field(key: &str, unit: Option<&str>) -> Field {
    Field::Plugin(PluginField::new(ID, key, unit).expect("valid"))
}

#[test]
fn the_plugins_fields_follow_the_own_ones_one_entry_per_unit() {
    let (offered, chosen) = choices(Field::Size, &plugins());
    let own = Field::ALL.len();
    let names: Vec<String> = offered[own..].iter().map(ToString::to_string).collect();
    assert_eq!(
        names,
        [
            "Image facts: Width (px)",
            "Image facts: Width (cm)",
            "Image facts: Author"
        ]
    );
    assert_eq!(offered[own].field, plugin_field("width", Some("px")));
    assert_eq!(
        (chosen.field, chosen.to_string()),
        (Field::Size, "Size".to_owned())
    );
}

#[test]
fn a_column_whose_plugin_is_gone_keeps_its_field() {
    let gone = plugin_field("width", Some("px"));
    let (offered, chosen) = choices(gone, &ContentCatalogue::default());
    assert_eq!(chosen.field, gone);
    assert_eq!(chosen.to_string(), "width (unavailable)");
    assert_eq!(offered.last(), Some(&chosen), "it is among the choices");
    let (_, first_unit) = choices(plugin_field("width", None), &plugins());
    assert_eq!(first_unit.to_string(), "Width (px)");
}

#[test]
fn a_plugins_numbers_stand_right() {
    let plugins = plugins();
    let align = |field| default_align(field, &plugins);
    assert_eq!(align(plugin_field("width", None)), Align::Right);
    assert_eq!(align(plugin_field("author", None)), Align::Left);
    assert_eq!(align(plugin_field("gone", None)), Align::Left);
    assert_eq!(align(Field::Size), Align::Right);
}
