use rc_engine::{
    ColumnSetSpec, Field,
    columns::{ContentFieldInfo, ContentLabel, ContentPluginInfo, FieldType},
};

use super::*;
use crate::app::file_list::shown::custom;

const ID: &str = "0193d3a0-1111-7abc-8def-0123456789ab";

fn label(key: &str, label: &str) -> ContentLabel {
    ContentLabel {
        key: key.to_owned(),
        label: label.to_owned(),
    }
}

fn catalogue() -> ContentCatalogue {
    ContentCatalogue {
        plugins: vec![ContentPluginInfo {
            id: ID.to_owned(),
            name: "Image facts".to_owned(),
            version: "1.0.0".to_owned(),
            prefix: "image".to_owned(),
            matching: rc_plugin_host::MatchSection::default(),
            fields: vec![ContentFieldInfo {
                key: "width".to_owned(),
                label: "Width".to_owned(),
                kind: FieldType::Integer,
                units: vec![label("px", "px"), label("cm", "cm")],
                choices: vec![label("rgb", "Colour"), label("grey", "Grey")],
                descending: true,
            }],
        }],
    }
}

fn field(key: &str, unit: Option<&str>) -> PluginField {
    PluginField::new(ID, key, unit).expect("valid")
}

/// The titles and notices of the columns after the name.
fn titles(
    fields: &[PluginField],
    catalogue: Option<&ContentCatalogue>,
) -> Vec<(String, Option<&'static str>)> {
    let fields: Vec<Field> = fields.iter().copied().map(Field::Plugin).collect();
    named(custom(&ColumnSetSpec::of(&fields), None), catalogue)
        .into_iter()
        .skip(1)
        .map(|shown| (shown.title.unwrap_or_default(), shown.notice))
        .collect()
}

#[test]
fn a_header_names_the_field_with_its_unit_and_says_why_a_column_is_empty() {
    let known = catalogue();
    let other = PluginField::new(&ID.replace('9', "8"), "width", None).expect("valid");
    let fields = [
        field("width", Some("cm")),
        field("width", None),
        field("depth", None),
        other,
    ];
    assert_eq!(
        titles(&fields, Some(&known)),
        [
            ("Width (cm)".to_owned(), None),
            ("Width (px)".to_owned(), None),
            (
                "depth (unavailable)".to_owned(),
                Some(t!("column.plugin_field_gone"))
            ),
            (
                "width (unavailable)".to_owned(),
                Some(t!("column.plugin_off"))
            ),
        ]
    );
    assert_eq!(
        titles(&fields[..1], None),
        [("width".to_owned(), None)],
        "not read yet is not missing"
    );
}

#[test]
fn a_title_of_the_persons_own_stays() {
    let mut spec = ColumnSetSpec::of(&[Field::Plugin(field("width", None))]);
    spec.columns[0].title = Some("W".to_owned());
    let shown = named(custom(&spec, None), Some(&catalogue()));
    assert_eq!(shown[1].title.as_deref(), Some("W"));
}

#[test]
fn a_value_is_written_as_its_kind() {
    let known = catalogue();
    let width = field("width", None);
    let text = |value: ContentValue| {
        let values: ContentValues = [("a.png".to_owned(), width, value)].into_iter().collect();
        let cells = PluginCells {
            values: Some(&values),
            catalogue: Some(&known),
        };
        assert_eq!(cells.text("b.png", &width), "", "another file has none");
        cells.text("a.png", &width)
    };
    assert_eq!(text(ContentValue::Integer(3840)), "3840");
    assert_eq!(text(ContentValue::Float(8.2944)), "8.294");
    assert_eq!(text(ContentValue::Boolean(true)), "Yes");
    assert_eq!(text(ContentValue::Boolean(false)), "No");
    assert_eq!(text(ContentValue::Choice(1)), "Grey");
    assert_eq!(text(ContentValue::Choice(9)), "", "no such choice");
    assert_eq!(text(ContentValue::Time("10:00:00".to_owned())), "10:00:00");
    let hostile = text(ContentValue::Text("a\nb\u{202e}c".to_owned()));
    assert!(!hostile.contains('\n') && !hostile.contains('\u{202e}'));
    assert_eq!(PluginCells::default().text("a.png", &width), "");
}
