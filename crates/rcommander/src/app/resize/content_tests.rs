//! What the window asks the engine for: the rows on screen of a panel whose column set shows a
//! plugin's field, once per change (RC-120-42).

use rc_engine::{ColumnSetSpec, ColumnSetsOutcome, Command, Outcome};

use super::*;
use crate::app::harness::Harness;

const ID: &str = "0193d3a0-1111-7abc-8def-0123456789ab";

/// The left panel in a new set of the name and a plugin's field; the set's id.
async fn with_plugin_column() -> (tempfile::TempDir, Harness, PluginField) {
    let (root, mut harness) = Harness::temp_with_db().await;
    let field = PluginField::new(ID, "width", Some("px")).expect("valid");
    let command = Command::CreateColumnSet {
        name: "Pictures".into(),
        spec: ColumnSetSpec::of(&[Field::Name, Field::Plugin(field)]),
    };
    let set = match harness.app.engine().dispatch(command).await {
        Ok(Outcome::ColumnSets(outcome)) => match *outcome {
            ColumnSetsOutcome::Saved { id } => id,
            other => panic!("saved, got {other:?}"),
        },
        other => panic!("column sets, got {other:?}"),
    };
    show(&harness, ListMode::Custom { set }).await;
    let sets = harness.app.engine().column_sets().await.expect("read");
    harness.send(wrap(ResizeMsg::Sets(sets))).await;
    // The harness runs no task: that one is there, and its answer comes by hand.
    assert!(
        harness.app.content_task().units() > 0,
        "a set with a plugin's field reads the plugins' fields"
    );
    harness.send(wrap(ResizeMsg::Content(Arc::default()))).await;
    harness.settle().await;
    (root, harness, field)
}

async fn show(harness: &Harness, mode: ListMode) {
    let command = Command::SetListMode {
        panel: Some(PanelId::Left),
        mode,
    };
    harness.app.engine().dispatch(command).await.expect("shown");
}

fn asked(harness: &Harness) -> Option<&Asked> {
    harness.app.resize.content.asked[PanelId::Left.index()].as_ref()
}

#[tokio::test]
async fn the_rows_on_screen_are_asked_for_while_the_set_is_shown() {
    let (_root, mut harness, field) = with_plugin_column().await;
    assert!(harness.app.resize.content.catalogue().is_some());
    // `App::update` asks after every message; the harness goes past it.
    harness.app.request_content();
    let shown = asked(&harness).expect("asked").clone();
    assert_eq!(shown.fields, [field]);
    assert_eq!(shown.rows, harness.app.pane(PanelId::Left).visible_range());
    assert!(harness.app.resize.content.asked[PanelId::Right.index()].is_none());

    harness.app.resize.content.read(Arc::default());
    assert!(asked(&harness).is_none(), "asked again with other plugins");
    harness.app.request_content();
    assert!(asked(&harness).is_some_and(|now| now.same(&shown)));

    show(&harness, ListMode::Full).await;
    harness.settle().await;
    harness.app.request_content();
    assert!(asked(&harness).is_none(), "the full view shows none");
}
