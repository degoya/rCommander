//! Ctrl+F12's dialog through `apply` (RC-100-92): it opens on the panel's mask or the newest
//! kept one, OK shows the files through the mask, the saved filters are saved, renamed, taken
//! and deleted through the engine. A call's task does not run in a test: its answer
//! ([`call`]) is awaited here and handed in, as the window's task would.

use rc_engine::{Command, FileFilter, PanelId, SavedFilter};
use tempfile::TempDir;

use super::*;
use crate::app::harness::{self, Harness};

/// `a.txt`, `b.log`, `notes.md` and `docs/` beside an engine with a database.
async fn opened() -> (TempDir, Harness) {
    let root = harness::tree(&[
        ("a.txt", "a"),
        ("b.log", "b"),
        ("notes.md", "n"),
        ("docs/", ""),
    ]);
    let harness = Harness::with_db(root.path()).await;
    (root, harness)
}

fn dialog(harness: &Harness) -> &FileFilterDialog {
    harness.app.tools.filter.as_ref().expect("the dialog")
}

async fn send(harness: &mut Harness, message: FilterMsg) {
    harness.send(wrap(message)).await;
}

/// The command the dialog runs for `message`, run on the engine as its task would, the answer
/// handed back.
async fn answered(harness: &mut Harness, message: FilterMsg) {
    let command = dialog(harness).command(&message).expect("a command");
    let answer = call(harness.app.engine().clone(), command).await;
    send(harness, answer).await;
}

fn shown(harness: &Harness) -> Vec<String> {
    harness
        .app
        .engine()
        .panel(PanelId::Left)
        .entries
        .iter()
        .map(|entry| entry.name.clone())
        .collect()
}

fn files_filter(harness: &Harness) -> FileFilter {
    harness
        .app
        .engine()
        .panel(PanelId::Left)
        .filter
        .files
        .clone()
}

#[tokio::test]
async fn ctrl_f12_opens_the_dialog_and_ok_shows_the_files_through_the_mask() {
    let (_root, mut harness) = opened().await;
    harness.press("Ctrl+F12").await;
    assert_eq!(dialog(&harness).mask, "*.*", "nothing kept yet");
    let before = harness.app.engine().panel(PanelId::Left).cursor;
    harness.press("ArrowDown").await;
    assert_eq!(
        harness.app.engine().panel(PanelId::Left).cursor,
        before,
        "the dialog has the keys"
    );
    send(&mut harness, FilterMsg::Mask("*.txt".into())).await;
    harness.press("Enter").await;
    assert!(harness.app.tools.filter.is_none());
    assert_eq!(files_filter(&harness), FileFilter::Mask("*.txt".into()));
    assert_eq!(shown(&harness), ["docs", "a.txt"], "folders stay");
    assert_eq!(
        harness.app.mask_history.first().map(String::as_str),
        Some("*.txt")
    );

    // Open again on the panel's mask; Escape changes nothing.
    harness.press("Ctrl+F12").await;
    assert_eq!(dialog(&harness).mask, "*.txt");
    send(&mut harness, FilterMsg::Mask("*.log".into())).await;
    harness.press("Escape").await;
    assert!(harness.app.tools.filter.is_none());
    assert_eq!(files_filter(&harness), FileFilter::Mask("*.txt".into()));
}

/// ArrowUp brings back the older kept masks, ArrowDown the newer ones.
#[tokio::test]
async fn the_arrows_bring_back_the_kept_masks() {
    let (_root, mut harness) = opened().await;
    for mask in ["*.log", "*.md"] {
        harness.press("Ctrl+F12").await;
        send(&mut harness, FilterMsg::Mask(mask.into())).await;
        send(&mut harness, FilterMsg::Ok).await;
    }
    harness.press("Ctrl+F10").await;
    harness.press("Ctrl+F12").await;
    assert_eq!(dialog(&harness).mask, "*.md", "the newest kept mask");
    harness.press("ArrowUp").await;
    assert_eq!(dialog(&harness).mask, "*.log");
    harness.press("ArrowUp").await;
    assert_eq!(dialog(&harness).mask, "*.log", "no older one");
    harness.press("ArrowDown").await;
    assert_eq!(dialog(&harness).mask, "*.md");
}

#[tokio::test]
async fn saved_filters_are_saved_renamed_taken_and_deleted() {
    let (_root, mut harness) = opened().await;
    harness.press("Ctrl+F12").await;
    let listed = call(harness.app.engine().clone(), Command::ListFileFilters).await;
    assert_eq!(listed, FilterMsg::Listed(Ok(Vec::new())));
    send(&mut harness, listed).await;
    assert_eq!(
        dialog(&harness).command(&FilterMsg::Rename),
        None,
        "none chosen"
    );

    send(&mut harness, FilterMsg::Mask("*.txt".into())).await;
    send(&mut harness, FilterMsg::Name("Text".into())).await;
    answered(&mut harness, FilterMsg::Save).await;
    assert_eq!(
        dialog(&harness).chosen,
        Some(0),
        "the cursor on the saved one"
    );

    send(&mut harness, FilterMsg::Name("Plain".into())).await;
    answered(&mut harness, FilterMsg::Rename).await;
    send(&mut harness, FilterMsg::Mask("*.md".into())).await;
    send(&mut harness, FilterMsg::Name("Docs".into())).await;
    answered(&mut harness, FilterMsg::Save).await;
    let saved = |name: &str, mask: &str| SavedFilter {
        name: name.into(),
        mask: mask.into(),
    };
    assert_eq!(
        dialog(&harness).saved,
        [saved("Docs", "*.md"), saved("Plain", "*.txt")],
        "by name"
    );
    assert_eq!(dialog(&harness).chosen, Some(0));

    send(&mut harness, FilterMsg::Choose(1)).await;
    assert_eq!(dialog(&harness).mask, "*.txt");
    assert_eq!(dialog(&harness).name, "Plain");
    answered(&mut harness, FilterMsg::Delete).await;
    assert_eq!(dialog(&harness).saved, [saved("Docs", "*.md")]);
    assert_eq!(dialog(&harness).chosen, None);

    // A refusal stays in the dialog.
    send(&mut harness, FilterMsg::Name("  ".into())).await;
    answered(&mut harness, FilterMsg::Save).await;
    assert_eq!(dialog(&harness).note, Some("saved_filter_invalid"));

    send(&mut harness, FilterMsg::Take(0)).await;
    assert!(harness.app.tools.filter.is_none());
    assert_eq!(files_filter(&harness), FileFilter::Mask("*.md".into()));
    assert_eq!(shown(&harness), ["docs", "notes.md"]);
}

#[test]
fn the_arrows_on_the_list_move_between_the_saved_filters() {
    let mut dialog = FileFilterDialog::new(PanelId::Left, "*.*".into(), None);
    assert_eq!(dialog.neighbours(), (None, None), "an empty list");
    dialog.saved = ["A", "B", "C"]
        .map(|name| SavedFilter {
            name: name.into(),
            mask: "*".into(),
        })
        .to_vec();
    assert_eq!(dialog.neighbours(), (None, Some(0)), "the first after none");
    dialog.choose(1);
    assert_eq!(dialog.neighbours(), (Some(0), Some(2)));
    dialog.choose(2);
    assert_eq!(dialog.neighbours(), (Some(1), None));
}
