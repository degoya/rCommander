//! What the results window of the virus check does with a file: jump to it, the recycle bin for the
//! marked ones - each looked at again first -, and the report written to a file.

use iced::Task;
use rc_engine::{
    Command, CursorTarget, DeleteMode, DeleteRequest, Engine, Entry, ErrorPolicy, JobId, Outcome,
    ScanLine, ScanOutcome,
};
use rc_vfs::{BackendId, VfsPath};

use super::{
    ScanMsg,
    results::{Ask, Fate, Look, ResultsWindow},
    start::outermost,
    wrap,
};
use crate::{
    app::{
        App, Effect,
        file_ops::{FollowUp, Submit},
    },
    i18n::error_text,
};

impl App {
    /// The active panel shows the folder of the row's file, the cursor on it. In an archive on a
    /// server, which no panel opens by its path, on the archive file.
    pub(super) fn scan_goto(&mut self) -> Vec<Effect> {
        let line = self
            .tools
            .scan
            .results
            .as_ref()
            .and_then(ResultsWindow::current);
        let Some(path) = line.map(|line| &line.path) else {
            return Vec::new();
        };
        let (folder, name) = match &path.backend {
            // Also the line of entries no listing shows, which stands at the archive's root.
            BackendId::Archive { outer, .. }
                if outermost(path) != &BackendId::Local || path.path.file_name().is_none() =>
            {
                (outer.parent(), outer.path.file_name())
            }
            _ => (path.parent(), path.path.file_name()),
        };
        let (Some(folder), Some(name)) = (folder, name) else {
            return Vec::new();
        };
        let place = if outermost(&folder) == &BackendId::Local {
            file_url(&rc_engine::shown_path(&folder).display().to_string())
        } else {
            self.location_text(&folder)
        };
        let commands = vec![
            Command::Navigate {
                panel: Some(self.active),
                path: place,
            },
            Command::SetCursor {
                panel: Some(self.active),
                target: CursorTarget::Name(name.to_string_lossy().into_owned()),
            },
        ];
        vec![Effect::Dispatch(self.active, commands)]
    }

    /// Whether a marked file has no recycle bin is asked here, not while the window draws.
    pub(super) fn scan_marks_changed(&mut self) {
        let engine = &self.engine;
        let Some(open) = self.tools.scan.results.as_mut() else {
            return;
        };
        let ResultsWindow {
            marked,
            report,
            bins,
            binless,
            ..
        } = open;
        *binless = marked
            .iter()
            .filter_map(|at| report.lines.get(*at))
            .any(|line| {
                line.path.backend != BackendId::Local
                    || *bins
                        .entry(line.path.parent())
                        .or_insert_with(|| engine.lacks_recycle_bin(&line.path))
            });
    }

    /// Yes to the question: the marked files are looked at again, off the window's thread.
    pub(super) fn look_again(&mut self) -> Vec<Effect> {
        let open = self.tools.scan.results.as_mut();
        let Some(open) = open.filter(|open| open.trash_ready()) else {
            return Vec::new();
        };
        open.ask = None;
        open.looking = true;
        let job = open.job;
        let lines: Vec<(usize, ScanLine)> = open
            .marked_lines()
            .map(|(at, line)| (at, line.clone()))
            .collect();
        let looks = look_at(self.engine.clone(), lines);
        vec![Effect::Task(Task::perform(looks, move |looks| {
            wrap(ScanMsg::Looked(job, looks))
        }))]
    }

    /// The marked files that are still the ones checked go into the recycle bin as one operation
    /// of the queue; the others stay, and their rows say why.
    pub(super) fn trash_the_same(&mut self, job: JobId, looks: Vec<(usize, Look)>) -> Vec<Effect> {
        let Some(open) = self
            .tools
            .scan
            .results
            .as_mut()
            .filter(|open| open.job == job)
        else {
            return Vec::new();
        };
        open.looking = false;
        let mut sources = Vec::new();
        for (at, look) in looks {
            let path = open
                .report
                .lines
                .get(at)
                .and_then(|line| written(&line.path));
            let fate = match (look, path) {
                (Look::Same, Some(path)) => {
                    sources.push(path);
                    continue;
                }
                (Look::Same, None) => Fate::Failed(error_text("unsupported")),
                (Look::Changed, _) => Fate::Changed,
                (Look::Gone, _) => Fate::Gone,
                (Look::Failed(code), _) => Fate::Failed(error_text(code)),
            };
            open.marked.remove(&at);
            open.fates.insert(at, fate);
        }
        if sources.is_empty() {
            return Vec::new();
        }
        let request = DeleteRequest {
            panel: Some(self.active),
            sources,
            mode: DeleteMode::Trash,
            on_error: ErrorPolicy::default(),
            queue: None,
            // Out of a duplicate result the person is asked as for every delete.
            delete_last_copies: false,
        };
        vec![Effect::Ops(Submit {
            panel: self.active,
            command: Command::OpsDelete(request),
            follow: FollowUp::Refresh,
            background: false,
            folders: Vec::new(),
        })]
    }

    pub(super) fn save_scan_report(&mut self) -> Vec<Effect> {
        let Some(open) = self.tools.scan.results.as_ref() else {
            return Vec::new();
        };
        let Some(Ask::Save(path)) = &open.ask else {
            return Vec::new();
        };
        if path.trim().is_empty() {
            return Vec::new();
        }
        let saved = save(self.engine.clone(), open.job, path.trim().to_owned());
        vec![Effect::Task(Task::perform(saved, |saved| {
            wrap(ScanMsg::Saved(saved))
        }))]
    }
}

/// Writes the report of `job` to `path`; the file's path, or the error code.
pub(super) async fn save(engine: Engine, job: JobId, path: String) -> Result<String, &'static str> {
    match engine.dispatch(Command::SaveScanReport { job, path }).await {
        Ok(Outcome::Scan(outcome)) => match *outcome {
            ScanOutcome::ReportSaved { path } => Ok(path.path.display().to_string()),
            ScanOutcome::Tested(_) => Err("unsupported"),
        },
        Ok(_) => Err("unsupported"),
        Err(error) => Err(error.code()),
    }
}

/// What each of `lines` is now, against the size and time it had in the check.
pub(super) async fn look_at(engine: Engine, lines: Vec<(usize, ScanLine)>) -> Vec<(usize, Look)> {
    let mut looks = Vec::with_capacity(lines.len());
    for (at, line) in lines {
        let look = match written(&line.path) {
            None => Look::Failed("unsupported"),
            Some(path) => match engine.dispatch(Command::Stat { panel: None, path }).await {
                Ok(Outcome::Stat { entry, .. }) => compared(&line, &entry),
                Ok(_) => Look::Failed("unsupported"),
                Err(error) if error.code() == "not_found" => Look::Gone,
                Err(error) => Look::Failed(error.code()),
            },
        };
        looks.push((at, look));
    }
    looks
}

fn compared(line: &ScanLine, now: &Entry) -> Look {
    if !now.is_dir_like() && now.size == line.size && now.modified == line.modified {
        Look::Same
    } else {
        Look::Changed
    }
}

/// A file of this computer as a command names it wherever the active panel stands: on a server's
/// panel a bare `/home/me/a.txt` would name the server's file of that path. `None` for any other
/// file, and for a name that is no Unicode text.
fn written(path: &VfsPath) -> Option<String> {
    (path.backend == BackendId::Local)
        .then(|| path.path.to_str().map(file_url))
        .flatten()
}

/// `file:///<path>` as `rc_engine::file_url` reads it: the three characters it takes for its own
/// are escaped.
pub(in crate::app) fn file_url(path: &str) -> String {
    let path = path
        .replace('%', "%25")
        .replace('?', "%3F")
        .replace('#', "%23");
    let slash = if path.starts_with('/') { "" } else { "/" };
    format!("{}{slash}{path}", rc_engine::file_url::SCHEME)
}
