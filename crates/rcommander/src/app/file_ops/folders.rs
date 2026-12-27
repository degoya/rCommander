//! The folders a dialog's names came from (RC-130-94). A dialog keeps them; OK works on nothing
//! once a panel shows another one. Its command carries them to the engine as pins, which hold for
//! the time between OK and the moment the engine reads its panels, and for a command that runs
//! again after a question.

use rc_engine::{McpPin, PanelId};

use crate::app::App;

impl App {
    /// The folder of `panel`; with `other` that of the other panel too, for a target or a place
    /// that is resolved against it.
    pub(in crate::app) fn folders(&self, panel: PanelId, other: bool) -> Vec<McpPin> {
        [Some(panel), other.then(|| panel.other())]
            .into_iter()
            .flatten()
            .map(|panel| McpPin {
                panel,
                path: self.pane(panel).state.path.clone(),
            })
            .collect()
    }

    /// Whether a panel shows another folder than `folders` say.
    pub(in crate::app) fn left_folders(&self, folders: &[McpPin]) -> bool {
        folders
            .iter()
            .any(|kept| self.pane(kept.panel).state.path != kept.path)
    }
}
