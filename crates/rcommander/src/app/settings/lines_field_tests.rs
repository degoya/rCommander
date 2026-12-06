use rc_engine::{Command, CursorTarget, PanelId, ignore_list::IGNORE_ENTRIES_KEY};

use super::*;
use crate::app::harness::{self, Harness};

fn owned(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| (*line).to_owned()).collect()
}

#[test]
fn a_typed_line_replaces_its_own_and_an_emptied_one_goes() {
    let lines = owned(&["*.bak", "Thumbs.db", ""]);
    assert_eq!(joined(&lines, 1, "desktop.ini"), "*.bak\ndesktop.ini");
    assert_eq!(
        joined(&lines, 2, "x"),
        "*.bak\nThumbs.db\nx",
        "the empty field adds one"
    );
    assert_eq!(joined(&lines, 0, ""), "Thumbs.db");
}

#[test]
fn added_lines_come_last_and_once() {
    let added = owned(&["THUMBS.DB", "C:\\temp", "C:\\temp"]);
    assert_eq!(
        with_lines("*.bak\n\nThumbs.db", &added),
        "*.bak\nThumbs.db\nC:\\temp",
        "a line known in another case, a blank one and a second copy go"
    );
    assert_eq!(with_lines("", &owned(&["x"])), "x");
}

/// The lines of the ignore list being edited in the open settings.
fn edited(harness: &Harness) -> String {
    let dialog = harness.app.settings.as_ref().expect("the settings");
    match dialog
        .draft
        .as_ref()
        .and_then(|draft| draft.field(IGNORE_ENTRIES_KEY))
    {
        Some(Field::Text(text)) => text.clone(),
        other => panic!("the ignore list as text, not {other:?}"),
    }
}

/// RC-100-92: "Add selected" adds the active panel's entry under the cursor as its whole path, a
/// second time nothing; with entries selected, those.
#[tokio::test]
async fn add_selected_takes_the_active_panels_entries_once() {
    let root = harness::tree(&[("a.bak", "x"), ("b.tmp", "x"), ("docs/", "")]);
    let db = rc_db::Db::open_in_memory().await.expect("db");
    let mut harness = Harness::on_db(root.path(), db.clone()).await;
    let cursor = Command::SetCursor {
        panel: Some(PanelId::Left),
        target: CursorTarget::Name("a.bak".into()),
    };
    harness.app.engine().dispatch(cursor).await.expect("cursor");
    harness.settle().await;
    harness.app.db = Some(db.clone());
    harness.send(Message::Settings(SettingsMessage::Open)).await;
    let loaded = crate::app::settings::load(harness.app.engine().clone(), db).await;
    harness
        .send(Message::Settings(SettingsMessage::Loaded(
            loaded.map(Box::new),
        )))
        .await;
    assert_eq!(edited(&harness), "");

    let add = || Message::Settings(SettingsMessage::AddSelected(IGNORE_ENTRIES_KEY));
    harness.send(add()).await;
    harness.send(add()).await;
    let folder = harness.app.pane(PanelId::Left).state.path.path.clone();
    let bak = folder.join("a.bak").display().to_string();
    assert_eq!(edited(&harness), bak, "the cursor's entry, once");

    for name in ["b.tmp", "docs"] {
        harness.app.panes[PanelId::Left.index()]
            .state
            .selection
            .insert(name.to_owned());
    }
    harness.send(add()).await;
    let tmp = folder.join("b.tmp").display().to_string();
    let docs = folder.join("docs").display().to_string();
    assert_eq!(edited(&harness), [bak, tmp, docs].join("\n"));
}
