use serde_json::json;

use super::*;
use crate::{Field, SortKey, SortOrder};

const ID: &str = "0193d3a0-1111-7abc-8def-0123456789ab";

#[test]
fn a_plugin_field_reads_and_writes_as_its_keys() {
    let field = PluginField::new(ID, "width", Some("px")).expect("valid");
    assert_eq!(
        (field.plugin(), field.field(), field.unit()),
        (ID, "width", Some("px"))
    );
    let written = json!({ "plugin": { "plugin": ID, "field": "width", "unit": "px" } });
    assert_eq!(
        serde_json::to_value(Field::Plugin(field)).expect("written"),
        written
    );
    assert_eq!(
        serde_json::from_value::<Field>(written).expect("read"),
        Field::Plugin(field)
    );

    let plain = PluginField::new(ID, "frames", None).expect("valid");
    assert_eq!(
        serde_json::to_value(plain).expect("written"),
        json!({ "plugin": ID, "field": "frames" })
    );
    let order = SortOrder {
        key: SortKey::Plugin(plain),
        descending: true,
    };
    let text = serde_json::to_string(&order).expect("written");
    assert_eq!(
        serde_json::from_str::<SortOrder>(&text).expect("read"),
        order,
        "a tab keeps the order"
    );
}

#[test]
fn a_hostile_id_or_key_is_refused() {
    let long = "a".repeat(MAX_KEY_CHARS + 1);
    for plugin in [
        "",
        "../../etc",
        &ID.to_uppercase(),
        &ID[1..],
        &format!("{ID}0"),
        &"-".repeat(36),
        &"a".repeat(36),
        "0193d3a0-1111-7abc-8def-01234567\u{202e}",
    ] {
        assert_eq!(
            PluginField::new(plugin, "width", None),
            Err(PluginFieldError::Plugin),
            "{plugin:?}"
        );
    }
    for key in ["", "Width", "a.b", "a b", "../a", "a\0", "b\u{202e}", &long] {
        assert_eq!(
            PluginField::new(ID, key, None),
            Err(PluginFieldError::Key),
            "{key:?}"
        );
        assert_eq!(
            PluginField::new(ID, "width", Some(key)),
            Err(PluginFieldError::Key),
            "{key:?}"
        );
    }
    assert!(PluginField::new(ID, &long[1..], None).is_ok());
    let more = json!({ "plugin": ID, "field": "width", "index": 3 });
    assert!(serde_json::from_value::<PluginField>(more).is_err());
}
