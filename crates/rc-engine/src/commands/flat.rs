//! `panel.branch_view` (Ctrl+B, Ctrl+Shift+B), `panel.feed_paths` ("Feed to listbox") and
//! `files.find_dialog` (Alt+F7): the flat view of a panel and the way into the find-files dialog.
//!
//! A flat view starts empty and is filled by a task of its own: the paths of its plan are read
//! one by one, its folders walked with the file search's walk (files only, links not followed,
//! hidden entries as the panels show them). What was found is shown sorted every
//! [`FLUSH_EVERY`] or so - less often as the list grows, so the sorting stays a small part of the
//! work - and once more at the end. Each flush checks that the panel still shows this run; when
//! it does not (the panel went elsewhere, or a refresh started a new run) the task ends there.
//!
//! A view read again (after a job, RC-130-35; the hidden-files switch) keeps what it shows until
//! the new reading is complete, then its cursor and selection as far as their files are there.

use std::{
    collections::HashSet,
    sync::Arc,
    time::{Duration, Instant},
};

use rc_vfs::{Entry, Vfs, VfsError, VfsPath};

use super::panel::resolve_path;
use crate::{
    CursorTarget, Engine, EngineError, EngineEvent, Outcome, PanelChange, PanelId, PanelState,
    flat::{FlatPlan, FlatSource, FlatView, MAX_FLAT_ENTRIES, SeenCopy, flat_name, next_run},
    search::{Filters, KindFilter, SearchCancel, SearchEvent, SearchQuery, Walk},
    sort::{names_for, sort_entries},
    state::{by_name, is_hidden},
};

/// How often a growing flat view (and a listing still arriving, `panel_listing.rs`) is shown at
/// least.
pub(super) const FLUSH_EVERY: Duration = Duration::from_millis(200);
/// Entries per millisecond between two flushes of a long list: 100 000 entries are shown about
/// every half second.
pub(super) const ENTRIES_PER_MS: usize = 200;

impl Engine {
    /// `panel.branch_view`: `show` starts the flat view of the panel's folder (with `selection`,
    /// of the selected folders and files, or the entry under the cursor); not `show` leaves it
    /// into the folder of the entry under the cursor, with the cursor on it; `None` switches.
    pub(crate) async fn branch_view(
        &self,
        panel: Option<PanelId>,
        selection: bool,
        show: Option<bool>,
    ) -> Result<Outcome, EngineError> {
        let id = self.resolve(panel);
        let flat = self.state().panel(id).flat.is_some();
        if !show.unwrap_or(!flat) {
            return if flat {
                self.leave_flat(id).await
            } else {
                Ok(Outcome::Panel(self.snapshot(Some(id))))
            };
        }
        let (path, source, plan) = {
            let state = self.state();
            let panel = state.panel(id);
            if selection {
                (panel.path.clone(), FlatSource::Selection, selected(panel))
            } else {
                let plan = FlatPlan {
                    walk: vec![panel.path.path.clone()],
                    ..FlatPlan::default()
                };
                (panel.path.clone(), FlatSource::Branch, plan)
            }
        };
        self.start_flat(id, path, source, Arc::new(plan))
    }

    /// `panel.feed_paths`: the panel shows `root` (its own folder when `None`) flat with the
    /// entries at `paths` (relative ones from `root`), each once; missing ones are counted as
    /// skipped. A `root` through an archive file (`C:\data\backup.zip`) is inside the archive:
    /// the search's hits from one archive (RC-100-93). With `groups`, one per path, the panel
    /// shows a duplicate result (RC-100-98); `seen` has each file as the search compared it
    /// (RC-130-53).
    pub(crate) async fn feed_paths(
        &self,
        panel: Option<PanelId>,
        root: Option<&str>,
        paths: &[String],
        groups: &[u32],
        seen: &[SeenCopy],
    ) -> Result<Outcome, EngineError> {
        if paths.len() > MAX_FLAT_ENTRIES {
            return Err(EngineError::InvalidSearch {
                reason: format!("at most {MAX_FLAT_ENTRIES} paths"),
            });
        }
        if !groups.is_empty() && groups.len() != paths.len() {
            return Err(EngineError::InvalidSearch {
                reason: "groups need one group per path".to_owned(),
            });
        }
        if !seen.is_empty() && (groups.is_empty() || seen.len() != paths.len()) {
            return Err(EngineError::InvalidSearch {
                reason: "seen needs groups and one file per path".to_owned(),
            });
        }
        let id = self.resolve(panel);
        let current = self.state().panel(id).path.clone();
        let mut root = root.map_or_else(|| current.clone(), |root| resolve_path(&current, root));
        if !self.vfs(&root)?.stat(&root.path).await?.is_dir_like() {
            match self.through_archive(&root).await? {
                Some(inside) => root = inside,
                None => return Err(VfsError::NotADirectory { path: root.path }.into()),
            }
        }
        let mut fed = HashSet::new();
        let mut plan = FlatPlan::default();
        for (at, path) in paths.iter().enumerate() {
            let path = resolve_path(&root, path).path;
            if fed.insert(path.clone()) {
                plan.feed(path, groups.get(at).copied(), seen.get(at).copied());
            }
        }
        let source = if groups.is_empty() {
            FlatSource::Paths
        } else {
            FlatSource::Duplicates
        };
        self.start_flat(id, root, source, Arc::new(plan))
    }

    /// `files.find_dialog`: announces that the find-files dialog is wanted for the panel.
    pub(crate) fn find_dialog(&self, panel: Option<PanelId>) -> Outcome {
        let id = self.resolve(panel);
        self.publish(EngineEvent::FindFiles { panel: id });
        Outcome::Panel(self.snapshot(Some(id)))
    }

    /// The panel's flat view read again: it stays as it is until the reading is complete, which
    /// keeps cursor and selection ([`Filler::flush`]). `None` when the panel shows no flat view.
    pub(crate) fn refresh_flat(&self, id: PanelId) -> Option<Result<Outcome, EngineError>> {
        let (path, flat) = {
            let state = self.state();
            let panel = state.panel(id);
            (panel.path.clone(), panel.flat.clone()?)
        };
        Some(self.reread_flat(id, path, &flat))
    }

    /// Starts a run that reads `flat`, the view panel `id` shows in `path`, again.
    fn reread_flat(
        &self,
        id: PanelId,
        path: VfsPath,
        flat: &FlatView,
    ) -> Result<Outcome, EngineError> {
        let vfs = self.vfs(&path)?;
        let run = next_run();
        let (snapshot, show_hidden) = {
            let mut state = self.state();
            let show_hidden = state.show_hidden;
            let active = state.active == id;
            let panel = state.panel_mut(id);
            match panel.flat.as_mut() {
                Some(shown) if shown.run == flat.run => {
                    shown.run = run;
                    shown.loading = true;
                }
                // The panel moved on meanwhile: it keeps where it went.
                _ => return Ok(Outcome::Panel(panel.snapshot(id, active))),
            }
            panel.show_hidden = show_hidden;
            (panel.snapshot(id, active), show_hidden)
        };
        self.publish(EngineEvent::Panel {
            panel: id,
            change: PanelChange::Navigated,
        });
        let filler = Filler::new(self.clone(), id, run, true);
        tokio::spawn(filler.fill(vfs, path, Arc::clone(&flat.plan), show_hidden));
        Ok(Outcome::Panel(snapshot))
    }

    /// The folder a flat view was made from, for the Ctrl+R command; `None` when the panel shows
    /// no flat view.
    pub(crate) fn flat_root(&self, id: PanelId) -> Option<VfsPath> {
        let state = self.state();
        let panel = state.panel(id);
        panel.flat.as_ref().map(|_| panel.path.clone())
    }

    /// The panel leaves its flat view into the folder of the entry under the cursor, the cursor
    /// on it; an empty view returns to its own folder.
    async fn leave_flat(&self, id: PanelId) -> Result<Outcome, EngineError> {
        let (root, name) = {
            let state = self.state();
            let panel = state.panel(id);
            let name = panel.cursor_entry().map(|entry| entry.name.clone());
            (panel.path.clone(), name)
        };
        let target = name.map(|name| root.join(name));
        let (Some(dir), Some(file)) = (
            target.as_ref().and_then(VfsPath::parent),
            target
                .as_ref()
                .and_then(|target| target.path.file_name())
                .map(|file| file.to_string_lossy().into_owned()),
        ) else {
            return self.show_path(id, root).await;
        };
        self.show_path(id, dir).await?;
        match self.set_cursor(Some(id), CursorTarget::Name(file)) {
            Ok(outcome) => Ok(outcome),
            // Gone, or hidden, meanwhile: the folder is shown all the same.
            Err(_) => Ok(Outcome::Panel(self.snapshot(Some(id)))),
        }
    }

    /// The panel shows `path` flat and empty, and a task fills it from `plan`.
    pub(super) fn start_flat(
        &self,
        id: PanelId,
        path: VfsPath,
        source: FlatSource,
        plan: Arc<FlatPlan>,
    ) -> Result<Outcome, EngineError> {
        let vfs = self.vfs(&path)?;
        let run = next_run();
        let (snapshot, show_hidden) = {
            let mut state = self.state();
            let show_hidden = state.show_hidden;
            let active = state.active == id;
            state.end_counts(id);
            let panel = state.panel_mut(id);
            let mut next = panel.next(path.clone(), Vec::new(), panel.sort, show_hidden);
            next.flat = Some(FlatView {
                source,
                loading: true,
                truncated: false,
                skipped: 0,
                plan: Arc::clone(&plan),
                run,
            });
            *panel = next;
            (panel.snapshot(id, active), show_hidden)
        };
        self.publish(EngineEvent::Panel {
            panel: id,
            change: PanelChange::Navigated,
        });
        let filler = Filler::new(self.clone(), id, run, false);
        tokio::spawn(filler.fill(vfs, path, plan, show_hidden));
        Ok(Outcome::Panel(snapshot))
    }
}

/// Whether the ignore list hides `entry` at `path` on the backend of `root` (RC-100-92).
fn ignored_at(root: &VfsPath, path: &std::path::Path, entry: &Entry) -> bool {
    path.parent().is_some_and(|dir| {
        crate::ignore_list::ignored(
            &VfsPath {
                backend: root.backend.clone(),
                path: dir.to_path_buf(),
            },
            entry,
        )
    })
}

/// The plan of Ctrl+Shift+B: the selected folders walked, the selected files as they are; the
/// entry under the cursor when nothing is selected, the whole folder in an empty one.
fn selected(panel: &PanelState) -> FlatPlan {
    let names: Vec<&String> = if panel.selection.is_empty() {
        panel
            .cursor_entry()
            .map(|entry| &entry.name)
            .into_iter()
            .collect()
    } else {
        panel.selection.iter().collect()
    };
    let mut plan = FlatPlan::default();
    // One index for every selected name: the folder is not searched once per name (RC-080-45).
    let listed = by_name(&panel.entries);
    for name in names {
        let Some(entry) = listed
            .get(name.as_str())
            .and_then(|&at| panel.entries.get(at))
        else {
            continue;
        };
        let path = panel.path.path.join(name);
        if entry.is_dir_like() {
            plan.walk.push(path);
        } else {
            plan.stat.push(path);
        }
    }
    if plan.walk.is_empty() && plan.stat.is_empty() {
        plan.walk.push(panel.path.path.clone());
    }
    plan
}

/// The task that fills one run of a flat view.
struct Filler {
    engine: Engine,
    panel: PanelId,
    run: u64,
    found: Vec<Entry>,
    skipped: u64,
    truncated: bool,
    last_flush: Instant,
    /// A shown view is read again: it changes once, when everything is read.
    again: bool,
}

impl Filler {
    fn new(engine: Engine, panel: PanelId, run: u64, again: bool) -> Self {
        Self {
            engine,
            panel,
            run,
            found: Vec::new(),
            skipped: 0,
            truncated: false,
            last_flush: Instant::now(),
            again,
        }
    }

    async fn fill(mut self, vfs: Arc<dyn Vfs>, root: VfsPath, plan: Arc<FlatPlan>, shown: bool) {
        for (at, path) in plan.stat.iter().enumerate() {
            let found = vfs.stat(path).await;
            if let Ok(entry) = &found {
                plan.note(at, entry);
            }
            match found {
                Ok(mut entry)
                    if (shown || !is_hidden(&entry)) && !ignored_at(&root, path, &entry) =>
                {
                    entry.name = flat_name(&root.path, path);
                    self.push(entry);
                }
                Ok(_) => {}
                // Moved or deleted since it was listed: it leaves the view.
                Err(VfsError::NotFound { .. }) if self.again => {}
                Err(_) => self.skipped += 1,
            }
            if self.truncated {
                break;
            }
            if !self.tick() {
                return;
            }
        }
        if !plan.walk.is_empty() && !self.truncated && !self.walk(vfs, &root, &plan, shown).await {
            return;
        }
        self.flush(true);
    }

    /// The files below the plan's folders; `false` once the panel shows something else.
    async fn walk(
        &mut self,
        vfs: Arc<dyn Vfs>,
        root: &VfsPath,
        plan: &FlatPlan,
        shown: bool,
    ) -> bool {
        let query = SearchQuery {
            filters: Filters {
                kind: KindFilter::Files,
                ..Filters::default()
            },
            skip_hidden: !shown,
            ..SearchQuery::default()
        };
        // No pattern and no text: nothing that could fail to compile.
        let Ok(compiled) = query.compile() else {
            return true;
        };
        let mut walk = Walk::new(
            vfs,
            root.backend.clone(),
            plan.walk.clone(),
            compiled,
            SearchCancel::default(),
        );
        while let Some(event) = walk.next().await {
            match event {
                SearchEvent::Hit(hit) if shown || !is_hidden(&hit.entry) => {
                    let mut entry = hit.entry;
                    entry.name = flat_name(&root.path, &hit.path.path);
                    self.push(entry);
                    if self.truncated {
                        return true;
                    }
                }
                SearchEvent::Skipped { .. } => self.skipped += 1,
                SearchEvent::Hit(_)
                | SearchEvent::Progress { .. }
                | SearchEvent::Duplicates(_)
                | SearchEvent::Finished { .. } => {}
            }
            if !self.tick() {
                return false;
            }
        }
        true
    }

    fn push(&mut self, entry: Entry) {
        self.found.push(entry);
        self.truncated = self.found.len() >= MAX_FLAT_ENTRIES;
    }

    /// Shows what was found when it is time; `false` once the panel shows something else.
    fn tick(&mut self) -> bool {
        let every = FLUSH_EVERY.max(Duration::from_millis(
            (self.found.len() / ENTRIES_PER_MS) as u64,
        ));
        if self.last_flush.elapsed() < every {
            return true;
        }
        if self.again {
            self.last_flush = Instant::now();
            return self.shown_in(self.engine.state().panel(self.panel));
        }
        self.flush(false)
    }

    /// The entries found so far, sorted in the panel's order, into the panel - with `done`, as
    /// the finished view. `false` when the panel no longer shows this run. The next flush is due
    /// counted from the end of this one: a sort slower than the interval (a long view in a debug
    /// build) would otherwise run the flushes back to back, one entry apart. The panel's filter
    /// stays in force; the cursor stays on its entry, or at its place when that is gone.
    fn flush(&mut self, done: bool) -> bool {
        loop {
            let (order, names) = {
                let state = self.engine.state();
                let panel = state.panel(self.panel);
                if !self.shown_in(panel) {
                    return false;
                }
                (panel.sort, names_for(&panel.path))
            };
            // Sorted outside the lock: the state never waits on a long sort.
            let mut sorted = self.found.clone();
            sort_entries(&mut sorted, order, names);
            {
                let mut state = self.engine.state();
                let panel = state.panel_mut(self.panel);
                if !self.shown_in(panel) {
                    return false;
                }
                if panel.sort != order {
                    // Sorted another way meanwhile: the next flush has it, the last one waits.
                    if done {
                        continue;
                    }
                    self.last_flush = Instant::now();
                    return true;
                }
                let cursor = panel.cursor_entry().map(|entry| entry.name.clone());
                let sizes = self.again.then(|| state.kept_sizes(self.panel, &sorted));
                let panel = state.panel_mut(self.panel);
                panel.dir_sizes = sizes.unwrap_or_else(|| Arc::clone(&panel.dir_sizes));
                panel.relist(sorted.into());
                panel.cursor = cursor
                    .and_then(|name| panel.index_of(&name))
                    .unwrap_or_else(|| panel.cursor.min(panel.entries.len().saturating_sub(1)));
                if self.again {
                    let kept = panel.selection.still_listed(&by_name(&panel.entries));
                    panel.selection = kept;
                }
                if let Some(flat) = panel.flat.as_mut() {
                    flat.loading = !done;
                    flat.truncated = self.truncated;
                    flat.skipped = self.skipped;
                }
            }
            self.engine.publish(EngineEvent::Panel {
                panel: self.panel,
                change: PanelChange::Listing,
            });
            if done {
                // Sorted by a plugin's field once every file is there (RC-120-42).
                self.engine.content_follow(self.panel);
            }
            self.last_flush = Instant::now();
            return true;
        }
    }

    fn shown_in(&self, panel: &PanelState) -> bool {
        panel.flat.as_ref().is_some_and(|flat| flat.run == self.run)
    }
}

#[cfg(test)]
#[path = "flat_tests.rs"]
mod tests;
