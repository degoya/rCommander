use super::*;

const ID: &str = "0193d3a0-1111-7abc-8def-0123456789ab";

fn texts(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, text)| ((*key).to_owned(), (*text).to_owned()))
        .collect()
}

fn catalogue(texts: &BTreeMap<String, String>) -> ContentCatalogue {
    let field = |name: &str, units: &[&str], choices: &[&str]| Field {
        name: name.to_owned(),
        field_type: FieldType::Integer,
        units: units.iter().map(|unit| (*unit).to_owned()).collect(),
        choices: choices.iter().map(|choice| (*choice).to_owned()).collect(),
        descending: false,
    };
    let fields = [
        field("width", &["px", "cm"], &[]),
        field("kind", &[], &["rgb"]),
    ];
    let matching = MatchSection {
        extensions: vec!["png".to_owned()],
        max_size: Some(100),
        ..MatchSection::default()
    };
    ContentCatalogue {
        plugins: vec![ContentPluginInfo::new(
            (ID, "Images", "1.0.0"),
            matching,
            &fields,
            texts,
        )],
    }
}

fn named(field: &str, unit: Option<&str>) -> PluginField {
    PluginField::new(ID, field, unit).expect("valid")
}

#[test]
fn the_plugins_words_name_its_keys_and_the_key_stands_without_them() {
    let scoped = format!("{ID}.field.width");
    let found = catalogue(&texts(&[
        (&scoped, "Width"),
        ("field.kind", "Colours"),
        ("unit.px", " "),
    ]));
    let fields = &found.plugins[0].fields;
    assert_eq!(fields[0].label, "Width");
    assert_eq!(fields[1].label, "Colours");
    assert_eq!(fields[0].units[0].label, "px", "a blank text names nothing");
    assert_eq!(fields[1].choices[0].label, "rgb");
}

#[test]
fn a_field_is_found_by_its_keys_and_not_once_they_are_gone() {
    let found = catalogue(&BTreeMap::new());
    assert_eq!(found.wanted(&named("width", Some("cm"))), Some((0, 1)));
    assert_eq!(found.wanted(&named("width", None)), Some((0, 0)));
    assert_eq!(found.wanted(&named("kind", None)), Some((1, 0)));
    let (_, unit) = found.find(&named("width", None)).expect("there");
    assert_eq!(unit.map(|unit| unit.key.as_str()), Some("px"));
    for gone in [
        named("depth", None),
        named("width", Some("inch")),
        named("kind", Some("px")),
        PluginField::new(&ID.replace('9', "8"), "width", None).expect("valid"),
    ] {
        assert_eq!(found.find(&gone), None, "{gone:?}");
        assert_eq!(found.wanted(&gone), None, "{gone:?}");
    }
}

#[test]
fn a_file_is_claimed_by_name_and_size() {
    let found = catalogue(&BTreeMap::new());
    let plugin = found.plugin(ID).expect("there");
    assert!(plugin.may_claim("a.PNG", 100));
    assert!(!plugin.may_claim("a.png", 101));
    assert!(!plugin.may_claim("a.txt", 1));
}
