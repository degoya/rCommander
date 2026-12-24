//! The dialog an `open` step opens that no step may open by its key: the settings, as they open
//! or on a page and a tab of it (RC-100-55) - `{ "open": "settings", "page": "appearance", "tab":
//! "themes" }` - and the workspaces' window - `{ "open": "workspaces" }`, whose key runs the
//! `GuiOnly` `workspaces.manager` (RC-100-68) -, and the own commands' window - `{ "open":
//! "commands" }`, as `usercmd.manager` opens it (RC-100-86) -, and the list "Server files being
//! edited" - `{ "open": "remote_edits" }`, filled with the demo's made-up edits (`demo.rs`), since
//! no server is reached here (RC-110-01) -, and the virus check's results - `{ "open":
//! "scan_results" }`, a made-up report, since no scanner is asked (RC-130-64). A page or a tab the settings do not have, a tab of
//! another page, a tab without its page, a page or tab that is no name, or a page or tab given to
//! any other window ends the run before a window opens.

use anyhow::{Result, bail};
use serde::Deserialize;
use serde_json::Value;

use crate::app::settings::{Page, Tab, tabs};

/// The dialog an `open` step names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RawOpening {
    Settings,
    Workspaces,
    Commands,
    RemoteEdits,
    ScanResults,
}

/// A dialog a step opens, checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opening {
    /// The settings, on `page` and `tab` when given; else on the page and tab they open on.
    Settings {
        page: Option<Page>,
        tab: Option<Tab>,
    },
    /// The workspaces' window, as Ctrl+Shift+W opens it.
    Workspaces,
    /// The own commands' window, as Configuration > "Own commands..." opens it.
    Commands,
    /// The list "Server files being edited", as the status bar's "N server files open" opens
    /// it, with made-up edits that go again after the shot.
    RemoteEdits,
    /// The virus check's results with a made-up report, which go again after the shot.
    ScanResults,
}

/// The settings' pages by the name a scene gives them.
pub const PAGES: [(&str, Page); 16] = [
    ("appearance", Page::Appearance),
    ("file_lists", Page::FileLists),
    ("viewer", Page::Viewer),
    ("folders", Page::Folders),
    ("keyboard", Page::Keyboard),
    ("terminal", Page::Terminal),
    ("vault", Page::Vault),
    ("host_keys", Page::HostKeys),
    ("retention", Page::Retention),
    ("mcp", Page::Mcp),
    ("programs", Page::Programs),
    ("transfers", Page::Transfers),
    ("plugins", Page::Plugins),
    ("import", Page::Import),
    ("updates", Page::Updates),
    ("about", Page::About),
];

/// `opening` with the step's `page` and `tab`, checked.
///
/// # Errors
///
/// A page or a tab is no name the settings have, a tab is not of the page, a tab comes
/// without its page, or another window than the settings is given a page or a tab.
pub fn check(opening: RawOpening, page: Option<&Value>, tab: Option<&Value>) -> Result<Opening> {
    let window = match opening {
        RawOpening::Workspaces => Some(("workspaces'", Opening::Workspaces)),
        RawOpening::Commands => Some(("own commands'", Opening::Commands)),
        RawOpening::RemoteEdits => Some(("remote edits'", Opening::RemoteEdits)),
        RawOpening::ScanResults => Some(("virus check's", Opening::ScanResults)),
        RawOpening::Settings => None,
    };
    if let Some((name, window)) = window {
        if page.is_some() || tab.is_some() {
            bail!("the {name} window has no pages or tabs");
        }
        return Ok(window);
    }
    let page = page.map(|page| named(page, "page", &PAGES)).transpose()?;
    let tabs: Vec<(&str, Tab)> = Page::ALL
        .into_iter()
        .flat_map(tabs::of)
        .map(|tab| (tabs::name(tab), tab))
        .collect();
    let tab = tab.map(|tab| named(tab, "tab", &tabs)).transpose()?;
    match (page, tab) {
        (None, Some(_)) => bail!("a tab of the settings needs its page"),
        (Some(page), Some(tab)) if !on_page(page, tab) => {
            bail!("the settings' page {page:?} has no tab {tab:?}")
        }
        _ => Ok(Opening::Settings { page, tab }),
    }
}

/// The item `value` names among `names`.
fn named<T: Copy>(value: &Value, what: &str, names: &[(&str, T)]) -> Result<T> {
    let Some(name) = value.as_str() else {
        bail!("a {what} of the settings is a name");
    };
    match names.iter().find(|(known, _)| *known == name) {
        Some((_, item)) => Ok(*item),
        None => bail!("the settings have no {what} '{name}'"),
    }
}

/// Whether `tab` is one of `page`'s tabs.
fn on_page(page: Page, tab: Tab) -> bool {
    tabs::of(page).contains(&tab)
}

#[cfg(test)]
#[path = "opening_tests.rs"]
mod tests;
