//! The component: `lib.rs` translated into the vocabulary of the contract, and the two files read
//! through rCommander. Built only for `wasm32`; what it holds beside the translation is the loop
//! over the windows of a file.
#![allow(
    unsafe_code,
    reason = "the canonical-ABI glue wit-bindgen generates is the only unsafe code here"
)]

// A plugin outside this repository has its own copy of the contract: `path: "wit"`.
wit_bindgen::generate!({
    path: "../../../crates/rc-plugin-api/wit",
    world: "compare-plugin",
});

use exports::rcommander::plugin::compare::{self as wit, Guest};
use rcommander::plugin::{source, types as wit_types};

use crate::types::{Change, ChangeKind, Failure, FailureKind};

struct Component;

/// The most bytes one `read-at` hands over.
const WINDOW: u32 = 1024 * 1024;

/// A file read whole, window by window. `[match] max_size` bounds it.
fn read_all(src: wit_types::Source) -> Result<Vec<u8>, Failure> {
    let size = source::info(src).size;
    let mut bytes = Vec::new();
    while (bytes.len() as u64) < size {
        // The person closed the window or compares something else.
        if source::should_stop() {
            return Err(Failure::of(FailureKind::Cancelled));
        }
        let window = source::read_at(src, bytes.len() as u64, WINDOW)
            .map_err(|_| Failure::of(FailureKind::Io))?;
        if window.is_empty() {
            break;
        }
        bytes.extend_from_slice(&window);
    }
    Ok(bytes)
}

impl Guest for Component {
    fn status() -> wit::CompareState {
        wit::CompareState::Ready
    }

    fn compare(
        a: wit_types::Source,
        b: wit_types::Source,
    ) -> Result<wit::Comparison, wit_types::Failure> {
        let old = read_all(a).map_err(to_wit)?;
        let new = read_all(b).map_err(to_wit)?;
        let found = crate::compare(&old, &new).map_err(to_wit)?;
        Ok(wit::Comparison {
            summary: wit::CompareSummary {
                added: found.summary.added,
                removed: found.summary.removed,
                changed: found.summary.changed,
                moved: found.summary.moved,
                truncated: found.summary.truncated,
            },
            changes: found.changes.into_iter().map(change).collect(),
            notices: found
                .notices
                .into_iter()
                .map(|notice| wit::Notice {
                    code: notice.code.to_owned(),
                    params: notice.params,
                })
                .collect(),
        })
    }
}

fn change(change: Change) -> wit::Change {
    wit::Change {
        kind: match change.kind {
            ChangeKind::Added => wit::ChangeKind::Added,
            ChangeKind::Removed => wit::ChangeKind::Removed,
            ChangeKind::Changed => wit::ChangeKind::Changed,
            ChangeKind::Moved => wit::ChangeKind::Moved,
        },
        path: change.path,
        column: change.column,
        old_value: change.old_value,
        new_value: change.new_value,
        old_line: change.old_line,
        new_line: change.new_line,
    }
}

fn to_wit(failure: Failure) -> wit_types::Failure {
    wit_types::Failure {
        kind: match failure.kind {
            FailureKind::BadData => wit_types::FailureKind::BadData,
            FailureKind::Cancelled => wit_types::FailureKind::Cancelled,
            FailureKind::Io => wit_types::FailureKind::Io,
        },
        code: failure.code.map(str::to_owned),
        params: Vec::new(),
    }
}

export!(Component);
