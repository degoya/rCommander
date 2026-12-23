use std::fs;

use serde_json::json;

use super::*;
use crate::{
    test_support::{Fixture, call},
    tools::plugin_field::tests::catalogue,
};

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn code(refused: &CallToolResult) -> Value {
    let text = refused.content[0].as_text().expect("text");
    let body: Value = serde_json::from_str(&text.text).expect("json");
    body["code"].clone()
}

#[test]
fn each_kind_of_value_is_written_as_json_and_a_slow_one_is_pending() {
    let asked = ListedFields::of(
        Arc::new(catalogue()),
        &names(&["image.width.px", "image.colour", "image.author"]),
    )
    .expect("known");
    let known = |value| ListedValue::Known(Some(value));
    let view = asked.view(vec![
        known(ContentValue::Integer(800)),
        known(ContentValue::Choice(1)),
        ListedValue::Pending,
    ]);
    assert_eq!(
        Value::Object(view),
        json!({
            "image.width.px": { "value": 800 },
            "image.colour": { "value": "grey" },
            "image.author": { "value": null, "pending": true },
        })
    );
    let view = asked.view(vec![
        ListedValue::Known(None),
        known(ContentValue::Choice(9)),
        known(ContentValue::Text("x".repeat(1000))),
    ]);
    assert_eq!(view["image.width.px"], json!({ "value": null }));
    assert_eq!(view["image.colour"], json!({ "value": null }));
    let text = view["image.author"]["value"].as_str().expect("text");
    assert_eq!(text.chars().count(), TEXT_MAX + 1);
}

#[test]
fn eight_fields_at_most_each_once_and_only_known_ones() {
    let of = |asked: &[&str]| ListedFields::of(Arc::new(catalogue()), &names(asked));
    let twice = of(&["image.colour", "image.colour"]).expect("known");
    assert_eq!(twice.names, ["image.colour"]);
    let refused = of(&["image.colour"; 9]).err().expect("too many");
    assert_eq!(code(&refused), "invalid_params");
    let refused = of(&["image.colour", "image.depth"]).err().expect("unknown");
    assert_eq!(code(&refused), "plugin_field_unknown");
}

/// Over the pipe: a listing without fields is as it was, an unknown field and too many are
/// refused, and so is a sort by a field no plugin has.
#[tokio::test]
async fn the_tools_refuse_a_field_no_plugin_has() {
    let fixture = Fixture::new();
    fs::write(fixture.root().join("a.png"), b"a").expect("write");
    let built = fixture.build().await;
    let client = built.client().await;
    let plain = call(&client, "list_dir", json!({ "fields": [] })).await;
    assert_eq!(plain["entries"][0]["name"], "a.png", "{plain}");
    assert!(plain["entries"][0].get("fields").is_none(), "{plain}");
    let unknown = call(&client, "list_dir", json!({ "fields": ["image.width"] })).await;
    assert_eq!(unknown["code"], "plugin_field_unknown", "{unknown}");
    let many = vec!["image.width"; 9];
    let many = call(&client, "list_dir", json!({ "fields": many })).await;
    assert_eq!(many["code"], "invalid_params", "{many}");

    let before = call(&client, "get_panel_state", json!({})).await;
    let sort = json!({ "key": "plugin", "field": "image.width" });
    let sort = call(&client, "panel_sort", sort).await;
    assert_eq!(sort["code"], "plugin_field_unknown", "{sort}");
    for wrong in [
        json!({ "key": "plugin" }),
        json!({ "key": "size", "field": "image.width" }),
    ] {
        let answer = call(&client, "panel_sort", wrong).await;
        assert_eq!(answer["code"], "invalid_params", "{answer}");
    }
    let state = call(&client, "get_panel_state", json!({})).await;
    assert_eq!(state, before, "nothing was sorted");
}
