//! Files from another program into a panel's folder: the last step of a drop, of Ctrl+V and of
//! virtual files that were read (`receive.rs`).

use std::path::PathBuf;

use rc_engine::{PanelId, PanelView};

use super::dropped;
use crate::{
    app::{
        App, Effect,
        file_ops::{FollowUp, Submit},
    },
    i18n::t,
};

impl App {
    /// Files from another program into the folder of `panel`: the queue copies them (moves them
    /// with `moving`), with its progress window and conflict questions. `over` more were left out
    /// before, past the limit of one drop.
    pub(super) fn copy_in(
        &mut self,
        panel: PanelId,
        paths: Vec<PathBuf>,
        over: usize,
        moving: bool,
    ) -> Vec<Effect> {
        if self.file_ops.modal() || self.drag.question.is_some() {
            self.pane_mut(panel).error = Some(t!("drop.busy").to_owned());
            return Vec::new();
        }
        if self.pane(panel).state.view != PanelView::Files {
            self.pane_mut(panel).error = Some(t!("drop.files_only").to_owned());
            return Vec::new();
        }
        let (paths, refused) = dropped::accept(paths, cfg!(windows));
        let refused = refused + over;
        if refused > 0 {
            self.info = Some(t!("drop.refused", count = refused));
        }
        let target = self.pane(panel).state.path.clone();
        let other = self.pane(panel.other()).state.path.clone();
        match dropped::transfer(panel, &target, &other, paths, moving) {
            Ok(command) => vec![Effect::Ops(Submit {
                panel,
                command,
                follow: FollowUp::Refresh,
                background: false,
                folders: Vec::new(),
            })],
            Err(dropped::Refusal::Nothing) => Vec::new(),
            Err(dropped::Refusal::NoLocalPanel) => {
                self.pane_mut(panel).error = Some(t!("drop.needs_local").to_owned());
                Vec::new()
            }
        }
    }
}
