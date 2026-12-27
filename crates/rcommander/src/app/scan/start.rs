//! Starting a check: every way in - the menu, the right click, the palette, a key, a button -
//! comes to [`App::start_scan`]. Files on this computer's drives are checked at once, with the
//! progress window of any job. Files on a server, a plugin's drive or a portable device have to
//! be read from there first, and an archive file can be checked entry by entry: both ask in a
//! small dialog.

use std::collections::HashSet;

use rc_engine::{Chord, Command, McpPin, PanelId, associations::is_archive_name};
use rc_vfs::{BackendId, VfsPath};

use super::{ScanMsg, known};
use crate::{
    app::{
        App, Effect, field_walk,
        file_ops::{FollowUp, Submit},
    },
    i18n::t,
};

/// The open dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartDialog {
    pub panel: PanelId,
    /// Where the files are read from, when that is not this computer.
    pub place: Option<String>,
    /// "Also check files inside archives"; `None` where the panel stands in an archive already.
    pub archives: Option<bool>,
    /// The panel's folder the dialog was opened for (RC-130-94).
    pub folders: Vec<McpPin>,
    /// Why "Check" did nothing.
    pub error: Option<&'static str>,
}

impl App {
    /// "Check for viruses" for `panel`: its selection, or the entry under the cursor.
    /// Switched off it starts nothing and says where the switch is.
    pub(in crate::app) fn start_scan(&mut self, panel: PanelId) -> Vec<Effect> {
        if !known::on() {
            self.info = Some(t!("scan.off").to_owned());
            return Vec::new();
        }
        let pane = self.pane(panel);
        let path = &pane.state.path;
        let away = outermost(path) != &BackendId::Local;
        let inside = matches!(path.backend, BackendId::Archive { .. });
        let names = pane.chosen_names();
        let chosen: HashSet<&str> = names.iter().map(String::as_str).collect();
        let archive = !inside
            && pane.entries().iter().any(|entry| {
                chosen.contains(entry.name.as_str())
                    && !entry.is_dir_like()
                    && is_archive_name(&entry.name)
            });
        // On `..` there is nothing to ask about: the engine says so.
        if names.is_empty() || !(away || archive) {
            return vec![submit(panel, false, self.folders(panel, false))];
        }
        self.tools.scan.start = Some(StartDialog {
            panel,
            place: away.then(|| self.location_text(path)),
            archives: (!inside).then_some(false),
            folders: self.folders(panel, false),
            error: None,
        });
        Vec::new()
    }

    pub(super) fn on_scan_start(&mut self, message: &ScanMsg) -> Vec<Effect> {
        let start = self.tools.scan.start.as_ref();
        let left = start.is_some_and(|open| self.left_folders(&open.folders));
        let scan = &mut self.tools.scan;
        match message {
            ScanMsg::Archives(on) => {
                if let Some(archives) = scan.start.as_mut().and_then(|open| open.archives.as_mut())
                {
                    *archives = *on;
                }
            }
            ScanMsg::Start => {
                if let Some(open) = scan.start.as_mut().filter(|_| left) {
                    open.error = Some("folder_changed");
                    return Vec::new();
                }
                if let Some(open) = scan.start.take() {
                    let archives = open.archives == Some(true);
                    return vec![submit(open.panel, archives, open.folders)];
                }
            }
            _ => scan.start = None,
        }
        Vec::new()
    }

    /// A key while the start dialog is open: Tab walks its ring, Enter checks, Escape cancels.
    pub(in crate::app) fn scan_start_key(&mut self, chord: &Chord) -> Vec<Effect> {
        if let Some(effects) = field_walk::walk_key(chord) {
            return effects;
        }
        match chord.key.as_str() {
            "Escape" if chord.is_plain() => self.on_scan_start(&ScanMsg::CancelStart),
            "Enter" if chord.is_plain() => self.on_scan_start(&ScanMsg::Start),
            _ => Vec::new(),
        }
    }
}

/// `scan.files` for the panel's selection. The panel is read again afterwards: a virus protection
/// may have taken a file away.
fn submit(panel: PanelId, archives: bool, folders: Vec<McpPin>) -> Effect {
    Effect::Ops(Submit {
        panel,
        command: Command::ScanFiles {
            panel: Some(panel),
            paths: Vec::new(),
            archives,
        },
        follow: FollowUp::Cursor(None),
        background: false,
        folders,
    })
}

/// The file system a location lies on in the end: an archive's is its file's.
pub(super) fn outermost(path: &VfsPath) -> &BackendId {
    let mut backend = &path.backend;
    while let BackendId::Archive { outer, .. } = backend {
        backend = &outer.backend;
    }
    backend
}
