//! The plugins' fields in the dialog (RC-130-02): what the list offers and inserts, that it is a
//! stop of the focus ring, and that a preview with values still to come goes on by itself.

use rc_engine::{
    RenamePlan,
    columns::{ContentFieldInfo, ContentLabel, ContentPluginInfo, FieldType},
};
use serde_json::json;

use super::*;
use crate::app::{
    Effect,
    field_walk::probe::{Screen, beside_a_file, walk_round},
    harness::Harness,
    multi_rename::{Preview, body, overlay},
};

const ID: &str = "0193d3a0-1111-7abc-8def-0123456789ab";
const OTHER: &str = "0193d3a0-2222-7abc-8def-0123456789ab";

fn info(key: &str, name: &str, units: &[&str]) -> ContentFieldInfo {
    ContentFieldInfo {
        key: key.to_owned(),
        label: name.to_owned(),
        kind: FieldType::Text,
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

fn plugin(id: &str, prefix: &str) -> ContentPluginInfo {
    ContentPluginInfo {
        id: id.to_owned(),
        name: "Image facts".to_owned(),
        version: "1.0.0".to_owned(),
        prefix: prefix.to_owned(),
        matching: rc_plugin_host::MatchSection::default(),
        fields: vec![
            info("width", "Width", &["px", "cm"]),
            info("author", "Author", &[]),
        ],
    }
}

fn catalogue(plugins: Vec<ContentPluginInfo>) -> Arc<ContentCatalogue> {
    Arc::new(ContentCatalogue { plugins })
}

/// The dialog on one file, with the plugin's fields.
async fn open() -> (tempfile::TempDir, Harness) {
    let (root, mut harness) = beside_a_file().await;
    harness.press("Ctrl+M").await;
    let fields = Answer::Fields(catalogue(vec![plugin(ID, "image")]));
    harness.send(wrap(MrMsg::Answer(fields))).await;
    (root, harness)
}

fn dialog(harness: &Harness) -> &MultiRenameDialog {
    harness.app.multi_rename.as_ref().expect("the dialog")
}

#[test]
fn the_list_has_one_entry_per_unit_the_engine_parses() {
    let offered = placeholders(&catalogue(vec![plugin(ID, "image")]));
    let shown: Vec<String> = offered.iter().map(ToString::to_string).collect();
    assert_eq!(
        shown,
        [
            "[=image.width.px]  Image facts: Width (px)",
            "[=image.width.cm]  Image facts: Width (cm)",
            "[=image.author]  Image facts: Author",
        ]
    );
    for field in &offered {
        assert!(rc_rename::parse(&field.text).is_ok(), "{field}");
    }
    let twice = catalogue(vec![plugin(ID, "image"), plugin(OTHER, "image")]);
    assert!(placeholders(&twice).is_empty(), "whose field would it be");
}

#[tokio::test]
async fn a_field_goes_into_the_mask_and_an_unknown_one_is_named_there() {
    let (_root, mut harness) = open().await;
    let insert = MrMsg::InsertField("[=image.width.px]".to_owned());
    harness.send(wrap(insert)).await;
    let dialog = dialog(&harness);
    assert_eq!(dialog.form.name_mask, "[N][=image.width.px]");
    // The engine of the test has no plugin.
    let Preview::Failed(error) = &dialog.preview else {
        panic!("no such field, got {:?}", dialog.preview);
    };
    assert_eq!(error.mask, Some((rc_engine::MaskField::Name, 4)));
}

#[tokio::test]
async fn the_list_is_a_stop_of_the_ring_and_not_there_without_a_plugin() {
    let (_root, mut harness) = open().await;
    let stops = {
        let shown = overlay(dialog(&harness), theme::tokens(false));
        let mut screen = Screen::new(shown).await;
        walk_round(&mut screen, "multi-rename").len()
    };
    let none = Answer::Fields(catalogue(Vec::new()));
    harness.send(wrap(MrMsg::Answer(none))).await;
    let shown = overlay(dialog(&harness), theme::tokens(false));
    let mut screen = Screen::new(shown).await;
    let without = walk_round(&mut screen, "multi-rename").len();
    assert_eq!(stops, without + 1);
}

#[tokio::test]
async fn a_preview_with_values_to_come_keeps_start_off_and_asks_again() {
    let (_root, mut harness) = open().await;
    let name = dialog(&harness).list.names()[0].clone();
    let plan = |conflict: serde_json::Value, new: &str| -> RenamePlan {
        let change = if new == name { "unchanged" } else { "rename" };
        serde_json::from_value(json!({
            "dir": "/x",
            "fs": { "names": "unix", "case_insensitive": false, "max_path": 4095 },
            "items": [{ "old": name, "new": new, "change": change, "conflict": conflict }],
        }))
        .expect("a plan")
    };
    let mut wait = FIRST_WAIT;
    for _ in 0..3 {
        let generation = dialog(&harness).generation;
        let waiting = plan(json!({ "kind": "field_pending" }), &name);
        let answer = MrMsg::Answer(Answer::Preview(generation, Box::new(Ok(waiting))));
        let asked = harness.app.on_multi_rename(answer);
        assert_eq!(dialog(&harness).preview, Preview::Reading { left: 1 });
        assert!(!dialog(&harness).can_start());
        wait *= 2;
        let [Effect::MultiRename(Call::Preview { request, .. })] = &asked[..] else {
            panic!("the preview once more");
        };
        assert_eq!(request.values_within, Some(wait));
        assert_eq!(dialog(&harness).generation, generation, "the same input");
    }
    let generation = dialog(&harness).generation;
    let there = Answer::Preview(generation, Box::new(Ok(plan(json!(null), "7.txt"))));
    assert!(harness.app.on_multi_rename(MrMsg::Answer(there)).is_empty());
    assert!(dialog(&harness).can_start());
    let start = harness.app.on_multi_rename(MrMsg::Start);
    let [Effect::MultiRename(Call::Run { command, .. })] = &start[..] else {
        panic!("a run");
    };
    let rc_engine::Command::MultiRenameApply(request) = command else {
        panic!("an apply, got {command:?}");
    };
    assert_eq!(request.expected, Some(vec!["7.txt".to_owned()]));
}

#[tokio::test]
async fn names_the_files_no_longer_give_are_previewed_anew() {
    let (_root, mut harness) = open().await;
    let before = dialog(&harness).generation;
    let refused = Answer::Queued {
        undo: false,
        result: Err("rename_preview_outdated"),
    };
    harness.send(wrap(MrMsg::Answer(refused))).await;
    assert!(dialog(&harness).generation > before);
}

/// The dialog's own window has the same content.
#[tokio::test]
async fn the_dialogs_window_shows_the_list_too() {
    let (_root, harness) = open().await;
    let mut screen = {
        let tokens = theme::tokens(false);
        let shown = theme::layout::window_body(body(dialog(&harness), tokens), tokens);
        Screen::new(shown).await
    };
    assert!(!walk_round(&mut screen, "multi-rename window").is_empty());
}
