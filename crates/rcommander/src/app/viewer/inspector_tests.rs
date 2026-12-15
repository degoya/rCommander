//! The inspector under the preview: which facts an entry's listing gives each section, how the
//! folds turn over, and the wiring - off until its setting is on, waiting for the preview, on the
//! entry under the cursor only, and its heading's click the same as the command.

use std::{
    fs,
    path::Path,
    time::{Duration, SystemTime},
};

use rc_db::Db;
use rc_engine::{
    Command, EngineEvent, EntryKind, InspectorSection, Owner, PanelId, PanelView, VfsPath,
    settings::{PREVIEW_COLUMN_KEY, PREVIEW_INSPECTOR_KEY},
};
use rc_vfs::{Attributes, WindowsFlags};

use super::{
    super::{
        ViewerMessage,
        dock::{Columns, DockRead, concerns, load, read_after},
        wrap,
    },
    Folds, InspectorMsg, LABEL_WIDTH, MAX_HEIGHT, cap, general, permissions,
};
use crate::{
    app::{
        Message,
        harness::{self, Harness},
    },
    i18n::fill_in,
    locale::Lang,
    theme::{TEXT_SIZE, ellipsis::estimate_width},
};

pub(super) const ON: Columns = Columns {
    favorites: false,
    preview: true,
    inspector: true,
};
const OFF: Columns = Columns {
    favorites: false,
    preview: true,
    inspector: false,
};

fn labels(facts: &[super::Fact]) -> Vec<&'static str> {
    facts.iter().map(|fact| fact.label).collect()
}

fn value<'a>(facts: &'a [super::Fact], label: &str) -> &'a str {
    facts
        .iter()
        .find(|fact| fact.label == label)
        .map(|fact| fact.value.as_str())
        .expect("the fact")
}

#[test]
fn a_file_has_its_name_kind_size_location_and_the_dates_its_listing_has() {
    let mut file = harness::entry("a.txt", EntryKind::File, 1536);
    let folder = VfsPath::local("/data/docs");
    let facts = general(&file, &folder);
    assert_eq!(
        labels(&facts),
        ["Name", "Type", "Size", "Location"],
        "no date the listing lacks"
    );
    assert_eq!(value(&facts, "Name"), "a.txt");
    assert_eq!(value(&facts, "Type"), "File");
    assert_eq!(value(&facts, "Size"), "1.5 KiB (1,536 bytes)");
    assert_eq!(
        value(&facts, "Location"),
        VfsPath::local("/data/docs").path.display().to_string()
    );
    let day = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    file.created = Some(day);
    file.modified = Some(day);
    file.accessed = Some(day);
    let facts = general(&file, &folder);
    assert_eq!(
        labels(&facts),
        [
            "Name", "Type", "Size", "Location", "Created", "Modified", "Accessed"
        ]
    );
    assert!(!value(&facts, "Modified").is_empty());
}

#[test]
fn a_folder_has_no_size_and_a_link_names_its_target() {
    let folder = VfsPath::local("/data");
    let dir = general(&harness::entry("sub", EntryKind::Dir, 0), &folder);
    assert_eq!(labels(&dir), ["Name", "Type", "Location"]);
    assert_eq!(value(&dir, "Type"), "Folder");
    let link = EntryKind::Symlink {
        target: "/elsewhere".into(),
        target_kind: None,
    };
    let facts = general(&harness::entry("l", link, 0), &folder);
    assert_eq!(value(&facts, "Type"), "Link to /elsewhere");
}

#[test]
fn permissions_are_the_owner_the_group_and_the_mode_as_rights_and_octal() {
    let mut entry = harness::entry("a.txt", EntryKind::File, 1);
    assert!(
        permissions(&entry).is_empty(),
        "an archive's entry has none"
    );
    entry.owner = Some(Owner {
        user: "ann".into(),
        group: "staff".into(),
    });
    entry.attributes = Attributes::from_mode(0o644);
    let facts = permissions(&entry);
    assert_eq!(labels(&facts), ["Owner", "Group", "Mode"]);
    assert_eq!(value(&facts, "Owner"), "ann");
    assert_eq!(value(&facts, "Group"), "staff");
    assert_eq!(value(&facts, "Mode"), "-rw-r--r-- (0644)");
    entry.attributes = Attributes::from_mode(0o4755);
    entry.kind = EntryKind::Dir;
    assert_eq!(value(&permissions(&entry), "Mode"), "drwsr-xr-x (4755)");
}

#[test]
fn on_windows_the_permissions_are_the_attribute_flags() {
    let mut entry = harness::entry("a.txt", EntryKind::File, 1);
    entry.attributes = Attributes {
        readonly: true,
        windows: Some(WindowsFlags {
            archive: true,
            ..WindowsFlags::default()
        }),
        ..Attributes::default()
    };
    let facts = permissions(&entry);
    assert_eq!(labels(&facts), ["Attributes"]);
    assert_eq!(value(&facts, "Attributes"), "ra--");
}

#[test]
fn the_folds_turn_over_one_section_or_all() {
    let mut folds = Folds::default();
    folds.set(Some(InspectorSection::Permissions), None, &[]);
    assert!(folds.folded(InspectorSection::Permissions));
    assert!(!folds.folded(InspectorSection::General));
    folds.set(Some(InspectorSection::Permissions), None, &[]);
    assert!(!folds.folded(InspectorSection::Permissions), "turned over");
    folds.set(Some(InspectorSection::General), Some(true), &[]);
    folds.set(Some(InspectorSection::General), Some(true), &[]);
    assert!(folds.folded(InspectorSection::General), "set, not turned");
    // All: fold what is open, and only when all are folded unfold.
    folds.set(None, None, &[]);
    assert!(folds.folded(InspectorSection::Permissions));
    folds.set(None, None, &[]);
    assert!(
        !folds.folded(InspectorSection::General) && !folds.folded(InspectorSection::Permissions)
    );
    folds.set(None, Some(true), &[]);
    folds.set(Some(InspectorSection::General), Some(false), &[]);
    assert!(!folds.folded(InspectorSection::General));
    assert!(folds.folded(InspectorSection::Permissions));
}

#[tokio::test]
async fn the_switch_is_off_by_default_and_reads_what_is_stored() {
    assert!(concerns(PREVIEW_INSPECTOR_KEY));
    let db = Db::open_in_memory().await.expect("db");
    assert!(!load(db.clone()).await.inspector, "off by default");
    db.set(PREVIEW_INSPECTOR_KEY, &true).await.expect("set");
    assert!(load(db).await.inspector);
}

/// A change of the inspector's setting, as the window gets it, turns the inspector on and leaves
/// the preview column a command showed.
#[tokio::test]
async fn a_change_of_the_setting_leaves_the_columns_a_command_set() {
    let root = tree();
    let db = Db::open_in_memory().await.expect("db");
    let mut harness = Harness::on_db(root.path(), db.clone()).await;
    harness.send(wrap(ViewerMessage::DockWidth(1600.0))).await;
    let off = Columns {
        preview: false,
        ..OFF
    };
    harness
        .send(wrap(ViewerMessage::Dock(off, DockRead::All)))
        .await;
    harness
        .app
        .engine()
        .dispatch(Command::TogglePreviewColumn { shown: Some(true) })
        .await
        .expect("dispatched");
    harness.settle().await;
    assert!(harness.app.dock_shown().preview, "shown from the View menu");
    db.set(PREVIEW_INSPECTOR_KEY, &true).await.expect("set");
    let key = PREVIEW_INSPECTOR_KEY.to_owned();
    let changed = Message::Engine(EngineEvent::SettingChanged { key: key.clone() });
    assert!(harness.app.viewer_intercept(&changed).is_some(), "read");
    harness.send(wrap(read_after(db.clone(), key).await)).await;
    assert!(harness.app.viewers.dock.wanted.inspector, "now on");
    assert!(harness.app.dock_shown().preview, "the column stays");
    // A column's own key reads all of them again.
    db.set(PREVIEW_COLUMN_KEY, &false).await.expect("set");
    let read = read_after(db, PREVIEW_COLUMN_KEY.to_owned()).await;
    harness.send(wrap(read)).await;
    assert!(!harness.app.dock_shown().preview);
}

/// `sub/`, then `a.txt`.
fn tree() -> tempfile::TempDir {
    harness::tree(&[("sub/", ""), ("a.txt", "alpha\n")])
}

pub(super) async fn standing(root: &tempfile::TempDir, wanted: Columns) -> Harness {
    let mut harness = Harness::headless(root.path()).await;
    harness.send(wrap(ViewerMessage::DockWidth(1600.0))).await;
    harness
        .send(wrap(ViewerMessage::Dock(wanted, DockRead::All)))
        .await;
    harness
}

fn drawn(harness: &Harness) -> bool {
    let tokens = crate::theme::tokens(false);
    harness.app.inspector(tokens, MAX_HEIGHT).is_some()
}

#[tokio::test]
async fn the_inspector_waits_for_the_preview_and_follows_the_cursor() {
    let root = tree();
    let mut harness = standing(&root, ON).await;
    assert!(!drawn(&harness), "nothing before the first key or click");
    // The cursor stands on the `..` row first: the preview shows nothing and so does the inspector.
    harness.press("ArrowUp").await;
    assert!(harness.app.inspected().is_none(), "on `..`");
    harness.press("ArrowDown").await;
    let (entry, folder) = harness.app.inspected().expect("on sub");
    assert_eq!(entry.name, "sub");
    assert_eq!(folder, VfsPath::local(root.path()));
    assert!(drawn(&harness));
    harness.press("ArrowDown").await;
    let (entry, _) = harness.app.inspected().expect("on a.txt");
    assert_eq!(entry.name, "a.txt");
    harness.press("ArrowUp").await;
    harness.press("ArrowUp").await;
    assert!(harness.app.inspected().is_none(), "back on `..`");
    assert!(!drawn(&harness));
    harness.press("ArrowDown").await;
    harness.press("Tab").await;
    assert_eq!(
        harness.app.viewers.quick.as_ref().expect("on").source,
        PanelId::Right
    );
    harness.press("ArrowDown").await;
    let right = harness.app.pane(PanelId::Right);
    let at = right
        .entries()
        .get(right.cursor())
        .expect("an entry")
        .name
        .clone();
    let (entry, _) = harness.app.inspected().expect("the active panel's");
    assert_eq!(entry.name, at, "the right panel's cursor, not the left's");
}

/// A panel that shows its terminal or its tree gives the preview, and so the inspector, nothing.
#[tokio::test]
async fn the_inspector_describes_nothing_for_a_panel_without_files() {
    let root = tree();
    let mut harness = standing(&root, ON).await;
    harness.press("ArrowDown").await;
    assert!(harness.app.inspected().is_some());
    harness.app.pane_mut(PanelId::Left).state.view = PanelView::Terminal;
    assert!(
        harness.app.inspected().is_none(),
        "before the preview follows"
    );
    harness.app.quick_follow();
    assert!(harness.app.inspected().is_none(), "after it");
    harness.app.pane_mut(PanelId::Left).state.view = PanelView::Files;
    harness.app.quick_follow();
    assert!(harness.app.inspected().is_some());
}

/// On a server the preview waits for the cursor to rest and keeps the file it showed meanwhile;
/// the inspector describes that file, not the entry the cursor has moved to.
#[tokio::test]
async fn the_inspector_describes_what_the_preview_shows_while_the_cursor_moves() {
    let root = tree();
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../rc-vfs/tests/fixtures/archives/tree.7z");
    fs::copy(&fixture, root.path().join("tree.7z")).expect("copy");
    let mut harness = standing(&root, ON).await;
    let inside = root.path().join("tree.7z").join("conformance");
    harness
        .app
        .engine()
        .dispatch(Command::Navigate {
            panel: None,
            path: inside.to_string_lossy().into_owned(),
        })
        .await
        .expect("into the archive");
    harness.settle().await;
    harness.press("ArrowDown").await;
    let turn = |harness: &Harness| harness.app.viewers.quick.as_ref().expect("on").turn;
    let at = |harness: &Harness| {
        let pane = harness.app.pane(PanelId::Left);
        pane.entries()
            .get(pane.cursor())
            .expect("an entry")
            .name
            .clone()
    };
    assert!(
        harness.app.inspected().is_none(),
        "nothing shown before the pause"
    );
    let first = at(&harness);
    let last = turn(&harness);
    harness.send(wrap(ViewerMessage::QuickRested(last))).await;
    let (entry, _) = harness.app.inspected().expect("shown after the pause");
    assert_eq!(entry.name, first);
    // The request is answered: the file stays on screen when the cursor leaves it.
    harness.app.viewers.quick.as_mut().expect("on").running = None;
    harness.press("ArrowDown").await;
    let second = at(&harness);
    assert_ne!(second, first);
    let (entry, _) = harness.app.inspected().expect("still the one shown");
    assert_eq!(entry.name, first, "not the entry under the cursor");
    let last = turn(&harness);
    harness.send(wrap(ViewerMessage::QuickRested(last))).await;
    let (entry, _) = harness.app.inspected().expect("the new one");
    assert_eq!(entry.name, second);
}

/// Every label fits its width in every language, by the estimate that errs wide.
#[test]
fn every_label_fits_in_every_language() {
    let keys = [
        "props.name",
        "props.type",
        "props.size",
        "props.location",
        "props.created",
        "props.modified",
        "props.accessed",
        "props.owner",
        "props.attributes",
        "inspector.group",
        "inspector.mode",
    ];
    for lang in [Lang::En, Lang::De, Lang::Fr, Lang::Es] {
        for key in keys {
            let label = fill_in(lang, key, &[]);
            let width = estimate_width(&label, TEXT_SIZE);
            assert!(width <= LABEL_WIDTH, "{lang:?} {key} {label}: {width}");
        }
    }
}

/// A short column keeps the preview most of its height; a tall one the cap.
#[test]
fn the_inspector_leaves_the_preview_two_thirds_of_a_short_column() {
    for height in [150.0, 250.0, 400.0, 800.0, 3000.0] {
        assert!(cap(height) <= height / 3.0 + 0.01, "{height}");
        assert!(cap(height) <= MAX_HEIGHT);
    }
    assert_eq!(cap(3000.0), MAX_HEIGHT);
    assert!(cap(0.0).abs() < f32::EPSILON);
}

#[tokio::test]
async fn the_inspector_is_off_until_its_setting_is_on_and_on_again() {
    let root = tree();
    let mut harness = standing(&root, OFF).await;
    harness.press("ArrowDown").await;
    assert!(!drawn(&harness), "setting off: the preview alone");
    harness
        .send(wrap(ViewerMessage::Dock(ON, DockRead::All)))
        .await;
    assert!(drawn(&harness));
    harness
        .send(wrap(ViewerMessage::Dock(OFF, DockRead::All)))
        .await;
    assert!(!drawn(&harness));
    harness
        .send(wrap(ViewerMessage::Dock(ON, DockRead::All)))
        .await;
    assert!(drawn(&harness), "on again in the same session");
}

#[tokio::test]
async fn the_inspector_describes_nothing_without_the_preview_column() {
    let root = tree();
    let mut harness = standing(&root, ON).await;
    harness.press("ArrowDown").await;
    harness
        .app
        .engine()
        .dispatch(Command::TogglePreviewColumn { shown: Some(false) })
        .await
        .expect("dispatched");
    harness.settle().await;
    assert!(!drawn(&harness));
    harness.press("Ctrl+Q").await;
    assert!(!drawn(&harness), "Quick View in the other panel");
}

#[tokio::test]
async fn the_command_folds_a_section_and_the_heading_s_click_runs_the_same() {
    let root = tree();
    let mut harness = standing(&root, ON).await;
    harness
        .app
        .engine()
        .dispatch(Command::FoldPreviewInspector {
            section: Some(InspectorSection::General),
            folded: Some(true),
        })
        .await
        .expect("dispatched");
    harness.settle().await;
    let folds = harness.app.viewers.dock.folds;
    assert!(folds.folded(InspectorSection::General));
    assert!(!folds.folded(InspectorSection::Permissions));
    // The click: the same command, through the window's dispatch.
    harness
        .send(wrap(ViewerMessage::Inspector(InspectorMsg::Fold(
            InspectorSection::General,
        ))))
        .await;
    harness.settle().await;
    assert!(
        !harness
            .app
            .viewers
            .dock
            .folds
            .folded(InspectorSection::General)
    );
    // No section: all.
    harness
        .app
        .engine()
        .dispatch(Command::FoldPreviewInspector {
            section: None,
            folded: None,
        })
        .await
        .expect("dispatched");
    harness.settle().await;
    let folds = harness.app.viewers.dock.folds;
    assert!(folds.folded(InspectorSection::General) && folds.folded(InspectorSection::Permissions));
}

#[tokio::test]
async fn the_command_announces_what_is_asked_and_reads_its_arguments() {
    let root = tree();
    let engine = harness::headless_engine(root.path()).await;
    let mut events = engine.subscribe();
    engine
        .dispatch(Command::FoldPreviewInspector {
            section: Some(InspectorSection::Permissions),
            folded: None,
        })
        .await
        .expect("announces");
    assert_eq!(
        events.try_recv().ok(),
        Some(EngineEvent::FoldInspector {
            section: Some(InspectorSection::Permissions),
            folded: None
        })
    );
    let unknown = serde_json::from_str::<Command>(
        r#"{"command":"view.fold_preview_inspector","params":{"section":"owner"}}"#,
    );
    assert!(unknown.is_err(), "no such section: {unknown:?}");
    let bare: Command =
        serde_json::from_str(r#"{"command":"view.fold_preview_inspector","params":{}}"#)
            .expect("the palette's spelling");
    assert_eq!(
        bare,
        Command::FoldPreviewInspector {
            section: None,
            folded: None
        }
    );
}
