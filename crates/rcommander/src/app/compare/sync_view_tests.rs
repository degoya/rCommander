use std::{path::PathBuf, sync::Arc};

use iced::Size;
use rc_engine::{
    VfsPath,
    sync::{ItemKind, PairState, SyncAction, SyncItem, SyncOptions, SyncPlan, SyncRow},
};

use super::{SyncDialog, form, found, not_known, nothing};
use crate::{app::harness::laid_out, theme};

/// The compare window at its smallest (`DialogWindow::Compare`), without its padding.
const SMALLEST: f32 = 720.0 - 2.0 * theme::layout::DIALOG_PADDING;

/// A plan with one file, only on the right.
fn plan() -> SyncPlan {
    SyncPlan {
        left: VfsPath::local("/l"),
        right: VfsPath::local("/r"),
        options: SyncOptions::default(),
        rows: vec![SyncRow {
            path: PathBuf::from("a.txt"),
            left: None,
            right: Some(SyncItem {
                kind: ItemKind::File,
                size: 1,
                modified: None,
            }),
            state: PairState::RightOnly,
            action: SyncAction::None,
            partial: false,
            unsure: false,
            field: None,
        }],
        skipped: 0,
    }
}

/// The sizes of the mode and the switches in a form `width` wide.
async fn switches(width: f32) -> Vec<Size> {
    let dialog = SyncDialog::new(VfsPath::local("/l"), VfsPath::local("/r"));
    let shown = form(&dialog, theme::tokens(false));
    let node = laid_out(shown, Size::new(width, 600.0)).await;
    let row = &node.children()[0];
    for control in row.children() {
        let bounds = control.bounds();
        assert!(bounds.x + bounds.width <= width + 0.5, "{bounds:?}");
    }
    row.children()
        .iter()
        .map(|control| control.size())
        .collect()
}

/// RC-130-26: no switch of the form is squeezed at the window's smallest width; what does not fit
/// goes onto the next line.
#[tokio::test]
async fn the_switches_keep_their_size_in_the_smallest_window() {
    assert_eq!(switches(SMALLEST).await, switches(2000.0).await);
}

/// RC-130-26: what was left out is said beside the result, also where nothing is to do.
#[test]
fn a_comparison_that_left_something_out_says_so() {
    let mut plan = plan();
    plan.skipped = 2;
    plan.rows[0].unsure = true;
    plan.rows.push(SyncRow {
        state: PairState::NotCompared,
        unsure: false,
        ..plan.rows[0].clone()
    });
    let mut dialog = SyncDialog::new(VfsPath::local("/l"), VfsPath::local("/r"));
    dialog.start(1).expect("options");
    dialog.planned(Ok(Arc::new(plan)));
    let summary = dialog.summary().expect("a plan");
    let notes = not_known(&summary, &dialog);
    assert_eq!(notes.len(), 3, "{notes:?}");
    for text in [found(&summary, &dialog), nothing(Some(summary), &dialog)] {
        for note in &notes {
            assert!(text.contains(note.as_str()), "{text}");
        }
    }
}
