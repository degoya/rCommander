//! The samples of the virus check's commands (`registry_samples.rs` is full).

use crate::{Command, PanelId};

/// One of each `scan.*` command.
pub(super) fn scan() -> Vec<Command> {
    vec![
        Command::ScanFiles {
            panel: Some(PanelId::Left),
            paths: vec!["downloads".into()],
            archives: true,
        },
        Command::SaveScanReport {
            job: 7,
            path: "report.txt".into(),
        },
        Command::TestScanner {},
    ]
}
