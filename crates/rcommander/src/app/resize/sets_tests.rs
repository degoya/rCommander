//! A column set's width dragged in the header is kept in the set; the header's right click opens
//! the menu of the views (RC-100-90).

use rc_engine::{ColumnSetSpec, ColumnSetsOutcome, Command, Field, ListMode, Outcome, PanelId};

use crate::app::{
    Message,
    harness::Harness,
    resize::{ResizeMsg, Target},
    tabs::popup::PopupAction,
};

fn wrap(message: ResizeMsg) -> Message {
    Message::Resize(message)
}

/// A harness with the set "Photos" (name, size, created) read by the window; its id.
async fn with_set() -> (tempfile::TempDir, Harness, i64) {
    let (root, mut harness) = Harness::temp_with_db().await;
    let command = Command::CreateColumnSet {
        name: "Photos".into(),
        spec: ColumnSetSpec::of(&[Field::Name, Field::Size, Field::Created]),
    };
    let id = match harness.app.engine().dispatch(command).await {
        Ok(Outcome::ColumnSets(outcome)) => match *outcome {
            ColumnSetsOutcome::Saved { id } => id,
            other => panic!("saved, got {other:?}"),
        },
        other => panic!("column sets, got {other:?}"),
    };
    let sets = harness.app.engine().column_sets().await.expect("read");
    harness.send(wrap(ResizeMsg::Sets(sets))).await;
    (root, harness, id)
}

#[tokio::test]
async fn a_dragged_width_is_kept_in_the_set() {
    let (_root, mut harness, id) = with_set().await;
    let target = Target::SetColumn { set: id, index: 2 };
    let default = Field::Created.default_width();
    let wider = default + 40;
    harness
        .send(wrap(ResizeMsg::Width(target, f32::from(wider))))
        .await;
    let shown = harness.app.resize.set(id).expect("known");
    assert_eq!(
        shown.spec.columns[2].width, wider,
        "as wide as it is dragged"
    );
    // The sets read meanwhile do not take it back while it is held.
    let sets = harness.app.engine().column_sets().await.expect("read");
    assert_eq!(sets[0].spec.columns[2].width, default, "not kept yet");
    harness.send(wrap(ResizeMsg::Sets(sets))).await;
    let shown = harness.app.resize.set(id).expect("known");
    assert_eq!(shown.spec.columns[2].width, wider);
    // Escape brings the width of before: then they count again.
    let before = ResizeMsg::Width(target, f32::from(default));
    harness.send(wrap(before)).await;
    assert_eq!(harness.app.resize.held, None);
    harness
        .send(wrap(ResizeMsg::Width(target, f32::from(wider))))
        .await;
    harness.send(wrap(ResizeMsg::Held(target))).await;
    let stored = harness.app.engine().column_sets().await.expect("read");
    assert_eq!(stored[0].spec.columns[2].width, wider, "kept in the set");

    harness.send(wrap(ResizeMsg::Reset(target))).await;
    let stored = harness.app.engine().column_sets().await.expect("read");
    assert_eq!(stored[0].spec.columns[2].width, default);
}

#[tokio::test]
async fn the_header_menu_lists_the_views_and_shows_the_one_taken() {
    let (_root, mut harness, id) = with_set().await;
    harness.send(wrap(ResizeMsg::Menu(PanelId::Left))).await;
    let popup = harness.app.tabs.popup.as_ref().expect("open");
    let action = PopupAction::View(ListMode::Custom { set: id });
    let row = popup
        .rows
        .iter()
        .find(|row| row.action.as_ref() == Some(&action))
        .expect("the set's row");
    assert_eq!(row.label, "Photos");
    let take = crate::app::tabs::TabsMessage::Take(PanelId::Left, action);
    harness.send(Message::Tabs(take)).await;
    assert_eq!(
        harness.app.engine().panel(PanelId::Left).mode,
        ListMode::Custom { set: id }
    );
}
