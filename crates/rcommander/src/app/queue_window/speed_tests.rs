//! The queue window's speed limit through `apply` (RC-130-83): the button, the field, its keys and
//! the setting it stores.

use iced::{Element, keyboard::key::Named};
use rc_db::Db;
use rc_engine::settings::stored_setting;
use serde_json::json;

use super::*;
use crate::{
    app::{
        field_walk::probe::{Screen, press_every_stop, press_on, walk_round},
        harness::Harness,
    },
    theme,
};

const KIB: u64 = 1024;

fn limit(message: LimitMsg) -> Message {
    msg(message)
}

fn window(harness: &Harness) -> &QueueWindow {
    harness.app.queue_window.as_ref().expect("the queue window")
}

/// The queue window open over an app with a database.
async fn opened() -> (tempfile::TempDir, Harness, Db) {
    let root = tempfile::tempdir().expect("temp dir");
    let db = Db::open_in_memory().await.expect("db");
    let mut harness = Harness::on_db(root.path(), db.clone()).await;
    harness.press("Ctrl+Shift+Q").await;
    assert!(harness.app.queue_window.is_some(), "the window");
    (root, harness, db)
}

/// Enter sets the limit: stored, in force in the queue and shown, without a transfer or a restart.
#[tokio::test]
async fn the_field_sets_the_limit_of_the_running_queue() {
    let (_root, mut harness, db) = opened().await;
    assert_eq!(window(&harness).limit_kib, 0, "none out of the box");
    for (typed, kib) in [("512", 512), (" 64 ", 64), ("", 0)] {
        harness.send(limit(LimitMsg::Open)).await;
        harness.send(limit(LimitMsg::Input(typed.into()))).await;
        harness.send(limit(LimitMsg::Submit)).await;
        assert_eq!(window(&harness).limit_field, None, "closed");
        assert_eq!(harness.app.engine().ops().speed_limit(), kib * KIB);
        assert_eq!(window(&harness).limit_kib, kib, "shown");
        let stored = stored_setting(&db, TRANSFER_SPEED_LIMIT_KEY).await;
        assert_eq!(stored, Some(json!(kib)));
    }
}

/// The field opens with the limit that holds, also one set on the Transfers page or by an agent.
#[tokio::test]
async fn the_field_opens_with_the_limit_set_elsewhere() {
    let (_root, mut harness, _db) = opened().await;
    let set = Command::SetSetting {
        key: TRANSFER_SPEED_LIMIT_KEY.into(),
        value: json!(300),
    };
    harness.app.engine().dispatch(set).await.expect("stored");
    harness.settle().await;
    assert_eq!(window(&harness).limit_kib, 300);
    harness.send(limit(LimitMsg::Open)).await;
    let field = window(&harness).limit_field.as_ref().expect("the field");
    assert_eq!(field.text, "300");
}

#[tokio::test]
async fn a_value_that_is_no_limit_keeps_the_field_open_and_says_the_range() {
    let (_root, mut harness, _db) = opened().await;
    harness.send(limit(LimitMsg::Open)).await;
    for bad in ["31", "2000000", "-1", "fast", "1.5"] {
        harness.send(limit(LimitMsg::Input(bad.into()))).await;
        harness.send(limit(LimitMsg::Submit)).await;
        let field = window(&harness).limit_field.as_ref().expect("still open");
        assert!(field.refused, "{bad}");
        assert_eq!(harness.app.engine().ops().speed_limit(), 0, "{bad}");
    }
    harness.send(limit(LimitMsg::Input("32".into()))).await;
    let field = window(&harness).limit_field.as_ref().expect("open");
    assert!(!field.refused, "typing clears it");
}

/// While the field is open its keys are not the job list's; Escape closes the field and leaves the
/// window.
#[tokio::test]
async fn the_field_has_the_keys_and_escape_closes_it_alone() {
    let (_root, mut harness, _db) = opened().await;
    harness.send(limit(LimitMsg::Open)).await;
    for key in ["P", "Delete", "Ctrl+A"] {
        harness.press(key).await;
        assert!(window(&harness).limit_field.is_some(), "{key}");
        assert!(window(&harness).confirm.is_none(), "{key}");
    }
    harness.press("Escape").await;
    assert!(window(&harness).limit_field.is_none());
}

/// The button and the open field's buttons are stops of the ring.
#[tokio::test]
async fn the_limit_is_in_the_focus_ring() {
    let (_root, mut harness, _db) = opened().await;
    {
        let base: Element<'_, Message> = iced::widget::space()
            .width(iced::Fill)
            .height(iced::Fill)
            .into();
        let layer = harness.app.queue_layer(base, theme::tokens(false));
        let mut screen = Screen::new(layer).await;
        walk_round(&mut screen, "queue window");
        let open = press_on(&mut screen, "Speed limit", Named::Enter);
        assert!(matches!(
            open[..],
            [Message::Queue(QueueMsg::Limit(LimitMsg::Open))]
        ));
    }
    harness.send(limit(LimitMsg::Open)).await;
    let base: Element<'_, Message> = iced::widget::space()
        .width(iced::Fill)
        .height(iced::Fill)
        .into();
    let layer = harness.app.queue_layer(base, theme::tokens(false));
    let mut screen = Screen::new(layer).await;
    let stops = walk_round(&mut screen, "queue window with the speed limit");
    assert_eq!(screen.loose_buttons(), 1, "only the head's X");
    press_every_stop(&mut screen, &stops, "queue window with the speed limit");
    let set = press_on(&mut screen, "OK", Named::Enter);
    assert!(matches!(
        set[..],
        [Message::Queue(QueueMsg::Limit(LimitMsg::Submit))]
    ));
}
