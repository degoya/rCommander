//! Tabs an import brings (RC-050-09): added behind a panel's tabs, or taking their place.

use rc_vfs::VfsPath;

use super::{TabSet, commands::split, rename::checked_title};
use crate::{Engine, EngineError, EngineEvent, PanelChange, PanelId};

/// One tab an import brings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ImportedTab {
    pub path: VfsPath,
    pub locked: bool,
    /// The name a person gave it there; one a tab cannot have leaves the folder's (RC-130-44).
    pub title: Option<String>,
}

impl ImportedTab {
    /// The name the tab takes here.
    fn name(&self) -> Option<String> {
        checked_title(self.title.as_deref()?).ok().flatten()
    }
}

impl Engine {
    /// Panel `panel` gets `tabs` with the panel's sort and mode: after its own tabs, the active one staying active; or with `replace` in their
    /// place, the one at `active` shown. Nothing happens for no tabs.
    ///
    /// # Errors
    ///
    /// With `replace`, the folder to show cannot be listed; the tabs stay as they were.
    pub(crate) async fn add_imported_tabs(
        &self,
        panel: PanelId,
        tabs: Vec<ImportedTab>,
        active: usize,
        replace: bool,
    ) -> Result<(), EngineError> {
        if tabs.is_empty() {
            return Ok(());
        }
        if replace {
            let set = {
                let mut guard = self.state();
                let state = &mut *guard;
                let (live, all) = split(state, panel);
                let made = tabs
                    .into_iter()
                    .map(|imported| {
                        let title = imported.name();
                        let mut tab = all.new_tab(imported.path, live.sort, live.mode);
                        tab.locked = imported.locked;
                        tab.title = title;
                        tab
                    })
                    .collect();
                TabSet::from_tabs(made, active)
            };
            if let Some(set) = set {
                self.show_tab_set(panel, set).await?;
            }
            return Ok(());
        }
        {
            let mut guard = self.state();
            let state = &mut *guard;
            state.sync_tab(panel);
            let (live, all) = split(state, panel);
            for imported in tabs {
                let title = imported.name();
                let mut tab = all.new_tab(imported.path, live.sort, live.mode);
                tab.locked = imported.locked;
                tab.title = title;
                all.push(panel, tab);
            }
        }
        self.publish(EngineEvent::Panel {
            panel,
            change: PanelChange::Tabs,
        });
        Ok(())
    }
}
