//! The virus check (RC-130-63): check files, try the scanner, save a check's report. The rows stay
//! while `scan.enabled` is off; the commands then answer `scan_off`.

use super::{CommandClass, CommandSpec};

/// This group's rows, sorted by id.
pub(super) const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "scan.files",
        class: CommandClass::Read,
        summary: "Check files and folders for viruses with this computer's virus scanner; nothing is changed or deleted",
    },
    CommandSpec {
        id: "scan.save_report",
        class: CommandClass::GuiOnly,
        summary: "Save the report of a virus check as a new text file",
    },
    CommandSpec {
        id: "scan.test_scanner",
        class: CommandClass::GuiOnly,
        summary: "Try the virus scanner with the harmless test pattern and a harmless text",
    },
];

/// This group's [`Command`](super::Command) variants and their ids, in the order of its rows.
macro_rules! commands {
    ($next:ident, $rest:tt, { $($done:tt)* }) => {
        $next! { $rest, { $($done)*
            "scan.files" => ScanFiles {
                #[serde(default)]
                panel: Option<PanelId>,
                /// Absolute or relative; the selection or the entry under the cursor when empty.
                #[serde(default)]
                paths: Vec<String>,
                /// Each entry of an archive on its own too, one level deep.
                #[serde(default)]
                archives: bool,
            },
            "scan.save_report" => SaveScanReport {
                /// The virus check's job.
                job: rc_ops::JobId,
                /// The new file, on this computer.
                path: String,
            },
            "scan.test_scanner" => TestScanner {},
        } }
    };
}
pub(super) use commands;
