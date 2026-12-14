//! What a press of the button on a share's row in the favorites column does (RC-120-62,
//! `sections_view.rs`), by platform.
//!
//! On Windows disconnecting a network drive also forgets it for the next sign-in, so the button
//! never does it by itself there: it opens the drive menu's disconnect dialog (`network.rs`) with
//! the pressed share chosen, which says so and asks. Where the share is a mount point (macOS)
//! nothing is forgotten, and the button disconnects at once (`favorites.rs`); what the system
//! refuses, such as a share in use, shows in the status line.
//!
//! The platform is a value here, so both ways compile and are tested everywhere.

use super::actions::DriveAction;
use crate::app::{App, Effect};

/// What a press of a share's button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Press {
    /// The disconnect dialog opens with the share chosen.
    Dialog,
    /// The share is disconnected without a dialog.
    Direct,
}

impl Press {
    /// What a press does on this platform.
    pub(super) const fn here() -> Self {
        Self::on(cfg!(windows))
    }

    /// What a press does on Windows (`windows`) and elsewhere.
    pub(super) const fn on(windows: bool) -> Self {
        if windows { Self::Dialog } else { Self::Direct }
    }
}

impl App {
    /// The button of share `id` was pressed: its dialog opens for the active panel, or the share
    /// is disconnected at once, as `press` says.
    pub(super) fn share_pressed(&mut self, id: String, press: Press) -> Vec<Effect> {
        match press {
            Press::Dialog => {
                self.run_drive_action(self.active, DriveAction::UnmapNetwork, Some(id))
            }
            Press::Direct => self.eject_drive(id),
        }
    }
}

#[cfg(test)]
#[path = "share_button_tests.rs"]
mod tests;
