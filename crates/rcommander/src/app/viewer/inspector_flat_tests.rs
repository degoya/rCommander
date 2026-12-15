//! The inspector's fold-all over the sections that are drawn, and its entry in a branch view.

use std::{path::MAIN_SEPARATOR, time::Duration};

use rc_engine::{Command, InspectorSection, PanelId, VfsPath};

use super::{
    Folds,
    tests::{ON, standing},
};
use crate::app::harness;

/// Fold-all looks at the sections that are drawn: with Permissions absent (an archive entry that
/// stores none) and General folded, it unfolds General.
#[test]
fn fold_all_turns_over_the_sections_that_are_drawn() {
    let mut folds = Folds::default();
    let drawn = [InspectorSection::General];
    folds.set(Some(InspectorSection::General), Some(true), &drawn);
    folds.set(None, None, &drawn);
    assert!(!folds.folded(InspectorSection::General), "unfolded");
    folds.set(None, None, &drawn);
    assert!(folds.folded(InspectorSection::General), "and folded again");
}

/// The branch view lists `sub/b.txt` by that name; the inspector finds the entry by the path the
/// preview shows and names the folder the file lies in.
#[tokio::test]
async fn the_inspector_describes_an_entry_of_a_branch_view() {
    let root = harness::tree(&[("sub/", ""), ("sub/b.txt", "beta\n")]);
    let mut harness = standing(&root, ON).await;
    let branch = Command::BranchView {
        panel: None,
        selection: false,
        show: Some(true),
    };
    harness
        .app
        .engine()
        .dispatch(branch)
        .await
        .expect("branch view");
    for _ in 0..100 {
        harness.settle().await;
        if !harness.app.pane(PanelId::Left).entries().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    harness.press("ArrowDown").await;
    let (entry, folder) = harness.app.inspected().expect("on sub/b.txt");
    assert_eq!(entry.name, format!("sub{MAIN_SEPARATOR}b.txt"));
    assert_eq!(folder, VfsPath::local(root.path().join("sub")));
}
