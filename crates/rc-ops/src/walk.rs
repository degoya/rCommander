//! Counting before the work: every entry under the sources, with the totals for the
//! progress.
//!
//! The walk is depth first and pre-order - a directory comes before its contents, and a
//! directory's contents stay together - so a copy creates directories before their files and a
//! permanent delete, walking the list backwards, empties a directory before removing it. Links
//! are listed, never followed - but by a copy or a move with `ops.copy_links = contents`, which
//! walks a link to a folder as that folder (`links.rs`, RC-080-63) - and a listed name must be
//! one plain name.

use std::{
    collections::HashSet,
    ops::Range,
    path::{Path, PathBuf},
};

use rc_vfs::{Entry, EntryKind, VfsPath};

use crate::{
    Failure, JobState, OpsError,
    links::{Mark, Trail, is_dir_link},
    name::check_listed,
    runner::{Runner, Step, Stop, attempt},
};

/// One entry under a source.
#[derive(Debug, Clone)]
pub(crate) struct Item {
    /// Where it is, on the source backend.
    pub(crate) path: PathBuf,
    /// Its path below the source's parent: `name` for a source, `name/inner/...` below it.
    pub(crate) rel: PathBuf,
    pub(crate) entry: Entry,
}

impl Item {
    /// Whether the item counts as a file in the progress: anything but a directory.
    pub(crate) fn is_file(&self) -> bool {
        self.entry.kind != EntryKind::Dir
    }
}

/// Files and bytes of `items` under `rel` (itself included).
fn subtree(items: &[Item], rel: &Path) -> (u64, u64) {
    tally(items.iter().filter(|item| item.rel.starts_with(rel)))
}

/// Files and bytes of `items`. A size is what a backend or a server said: the sum saturates
/// (RC-120-26).
pub(crate) fn tally<'a>(items: impl Iterator<Item = &'a Item>) -> (u64, u64) {
    items
        .filter(|item| item.is_file())
        .fold((0, 0), |(files, bytes), item| {
            (files + 1, bytes.saturating_add(item.entry.size))
        })
}

/// The subtrees of a plan, and those a job gave up (RC-080-45). The walk keeps a directory's
/// contents right behind it, so a subtree is its item and the run of items under it - found
/// once, never by a pass over the whole plan per subtree. Where two sources share a name (a
/// flat view's `a/x` and `b/x`), their paths are shared too, and the plan is searched by path
/// as before.
pub(crate) struct Subtrees<'a> {
    items: &'a [Item],
    /// Every path is one item's, so subtrees are index ranges; worked out when the first
    /// subtree is asked for, so a transfer that gives none up costs nothing here.
    by_range: Option<bool>,
    /// By range: the last subtree given up. A transfer walks the plan in order, so the ones
    /// before it lie behind.
    skip: Range<usize>,
    /// By path: the subtrees given up.
    gone: Vec<&'a Path>,
}

impl<'a> Subtrees<'a> {
    pub(crate) fn new(items: &'a [Item]) -> Self {
        Self {
            items,
            by_range: None,
            skip: 0..0,
            gone: Vec::new(),
        }
    }

    fn by_range(&mut self) -> bool {
        let items = self.items;
        *self.by_range.get_or_insert_with(|| {
            let mut seen = HashSet::with_capacity(items.len());
            items.iter().all(|item| seen.insert(item.rel.as_path()))
        })
    }

    /// The index after the last item of the subtree of the item at `at`.
    fn end(&self, at: usize) -> usize {
        let rel = &self.items[at].rel;
        let below = self.items[at + 1..]
            .iter()
            .take_while(|item| item.rel.starts_with(rel))
            .count();
        at + 1 + below
    }

    /// Files and bytes of the subtree of the item at `at`, itself included.
    pub(crate) fn tally(&mut self, at: usize) -> (u64, u64) {
        if self.by_range() {
            tally(self.items[at..self.end(at)].iter())
        } else {
            subtree(self.items, &self.items[at].rel)
        }
    }

    /// Whether the item at `at` lies in a subtree given up; asked in the plan's order.
    pub(crate) fn skipped(&self, at: usize) -> bool {
        match self.by_range {
            // Nothing given up yet.
            None => false,
            Some(true) => self.skip.contains(&at),
            Some(false) => {
                let rel = &self.items[at].rel;
                self.gone.iter().any(|gone| rel.starts_with(gone))
            }
        }
    }

    /// Gives up the subtree of the item at `at`; its files and bytes, which count as done.
    pub(crate) fn give_up(&mut self, at: usize) -> (u64, u64) {
        if self.by_range() {
            let end = self.end(at);
            if !self.skip.contains(&at) {
                self.skip = at..end;
            }
            tally(self.items[at..end].iter())
        } else {
            let items = self.items;
            self.gone.push(&items[at].rel);
            subtree(items, &items[at].rel)
        }
    }
}

/// Notes that something in the folder `path` was left out, for every folder on the way to it.
fn note_gap(gaps: &mut HashSet<PathBuf>, path: &Path) {
    for folder in path.ancestors() {
        // The ones above are noted with it.
        if !gaps.insert(folder.to_path_buf()) {
            break;
        }
    }
}

impl Runner {
    /// Lists the folder `at` as a failure, without a question, when `count` of its names were left
    /// out of its listing: what they name does not arrive. A delete takes the folder with them or
    /// fails on it by itself.
    fn tell_left_out(&mut self, at: &VfsPath, count: u64) {
        if count == 0 || !self.tells_left_out {
            return;
        }
        let error = OpsError::NamesLeftOut {
            path: at.path.clone(),
            count,
        };
        let failure = Failure::new(at, &error);
        self.job.update(|snapshot| snapshot.failures.push(failure));
    }

    /// Every entry under `sources` on the source backend, counted into the progress. A source
    /// or a directory that cannot be read is a failing step like any other.
    pub(crate) async fn plan(&mut self, sources: &[VfsPath]) -> Result<Vec<Item>, Stop> {
        Ok(self.plan_following(sources, false).await?.0)
    }

    /// [`Runner::plan`]; with `follow` a link to a folder is planned as that folder, its
    /// contents behind it, unless it leads back into its own way ([`Trail::follow`]). The marks
    /// say, item by item, which are such links - and whether something below one was left out - and
    /// which lie below one; none without `follow`.
    pub(crate) async fn plan_following(
        &mut self,
        sources: &[VfsPath],
        follow: bool,
    ) -> Result<(Vec<Item>, Vec<Mark>), Stop> {
        self.job
            .update(|snapshot| snapshot.state = JobState::Counting);
        let mut items = Vec::new();
        let mut marks = Vec::new();
        // What was left out below a followed link: the folder it lay in, and every one above.
        let mut gaps: HashSet<PathBuf> = HashSet::new();
        for source in sources {
            self.checkpoint().await?;
            let src = std::sync::Arc::clone(&self.src);
            let Some(entry) = attempt!(
                self,
                source,
                src.stat(&source.path).await.map_err(Step::from)
            ) else {
                continue;
            };
            let name = source
                .path
                .file_name()
                .map_or_else(|| PathBuf::from(&entry.name), PathBuf::from);
            let first = Item {
                path: source.path.clone(),
                rel: name,
                entry,
            };
            let mut stack = vec![(first, Trail::default(), true)];
            while let Some((mut item, trail, top)) = stack.pop() {
                self.checkpoint().await?;
                let mut mark = Mark {
                    link: false,
                    below: trail.below(),
                    gap: false,
                };
                let mut inside = trail.clone();
                if follow
                    && is_dir_link(&item.entry)
                    && let EntryKind::Symlink { target, .. } = &item.entry.kind
                    && let Some(into) = trail.follow(&item.path, target, top)
                {
                    item.entry.kind = EntryKind::Dir;
                    mark.link = true;
                    inside = into;
                }
                if item.entry.kind != EntryKind::Dir {
                    self.progress.add_total(item.entry.size);
                    items.push(item);
                    if follow {
                        marks.push(mark);
                    }
                    continue;
                }
                let at = self.src_path(&item.path);
                let listed = attempt!(
                    self,
                    &at,
                    src.list_counted(&item.path).await.map_err(Step::from)
                );
                let Some(listed) = listed else {
                    // Unreadable: neither it nor its contents are touched.
                    if inside.below() {
                        note_gap(&mut gaps, &item.path);
                    }
                    continue;
                };
                self.tell_left_out(&at, listed.left_out);
                let mut left_out = listed.left_out > 0;
                let mut children = listed.entries;
                // Reversed, so the stack hands them out by name.
                children.sort_by(|a, b| b.name.cmp(&a.name));
                let listed = children.len();
                // What the panels' ignore list hides stays where it is, uncounted (`ignore.rs`).
                if let Some(ignore) = &self.ignore {
                    children.retain(|child| !ignore.ignores(&at, child));
                }
                left_out |= children.len() < listed;
                for child in children {
                    // A name a join would turn into a way out (`../x`, `/abs`) fails here: the
                    // entry is neither read nor written anywhere.
                    if attempt!(self, &at, check_listed(&child.name).map_err(Step::from)).is_none()
                    {
                        left_out = true;
                        continue;
                    }
                    let below = inside.child(&child.name);
                    let next = Item {
                        path: item.path.join(&child.name),
                        rel: item.rel.join(&child.name),
                        entry: child,
                    };
                    stack.push((next, below, false));
                }
                if left_out && inside.below() {
                    note_gap(&mut gaps, &item.path);
                }
                items.push(item);
                if follow {
                    marks.push(mark);
                }
                self.tick(false);
            }
        }
        for (item, mark) in items.iter().zip(&mut marks) {
            mark.gap = mark.link && gaps.contains(&item.path);
        }
        self.job
            .update(|snapshot| snapshot.state = JobState::Running);
        self.tick(true);
        Ok((items, marks))
    }
}

#[cfg(test)]
#[path = "walk_tests.rs"]
mod tests;
