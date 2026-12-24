//! The files of a virus check. A walk of its own beside [`Runner::plan`]: nothing it meets is a
//! question or a failure of the job, but a line of the report.

use std::path::PathBuf;

use rc_scan::Reason;
use rc_vfs::{Entry, EntryKind, VfsPath};

use super::{
    failure::result_of,
    place::Link,
    read::kept_out,
    report::{ScanLine, ScanResult, Tally},
};
use crate::{
    JobState,
    name::check_listed,
    runner::{Runner, Stop},
};

/// A file to check.
pub(super) struct Planned {
    pub(super) path: PathBuf,
    /// The number of the marked entry it belongs to ([`rc_scan::Sample::unit`]).
    pub(super) unit: u64,
    pub(super) entry: Entry,
}

impl Runner {
    /// Every file under `sources`, counted into the progress. What needs no opening to know - a
    /// link, a pipe, a folder that cannot be listed or lies in the cloud - goes into `tally` at once.
    pub(super) async fn plan_scan(
        &mut self,
        sources: &[VfsPath],
        link: &mut Link,
        tally: &mut Tally,
    ) -> Result<Vec<Planned>, Stop> {
        self.job
            .update(|snapshot| snapshot.state = JobState::Counting);
        let mut files = Vec::new();
        for (unit, source) in (0_u64..).zip(sources) {
            self.checkpoint().await?;
            let looked = self.look_at(link, &source.path).await?;
            let entry = match looked {
                Ok(entry) => entry,
                Err(error) => {
                    let unknown = Entry::new("", EntryKind::File);
                    self.known_already(tally, source.clone(), &unknown, result_of(&error));
                    continue;
                }
            };
            let mut stack = vec![(source.path.clone(), entry)];
            while let Some((path, entry)) = stack.pop() {
                self.checkpoint().await?;
                if entry.kind == EntryKind::File {
                    tally.known += 1;
                    self.progress.add_total(entry.size);
                    files.push(Planned { path, unit, entry });
                    continue;
                }
                if entry.kind != EntryKind::Dir || entry.attributes.cloud_only {
                    // Listing such a folder would fetch it.
                    let why = if entry.kind == EntryKind::Dir {
                        Reason::CloudOnly
                    } else {
                        kept_out(&entry, u64::MAX).unwrap_or(Reason::NotAFile)
                    };
                    self.known_already(tally, self.src_path(&path), &entry, why.into());
                    continue;
                }
                let listed = self.list_at(link, &path).await?;
                let listed = match listed {
                    Ok(listed) => listed,
                    Err(error) => {
                        self.known_already(tally, self.src_path(&path), &entry, result_of(&error));
                        continue;
                    }
                };
                let mut nameless = listed.left_out;
                let mut children = listed.entries;
                // Reversed, so the stack hands them out by name.
                children.sort_by(|a, b| b.name.cmp(&a.name));
                for child in children {
                    // A name that would lead out of the folder is not followed.
                    if check_listed(&child.name).is_err() {
                        nameless += 1;
                        continue;
                    }
                    stack.push((path.join(&child.name), child));
                }
                self.settled_together(tally, self.src_path(&path), &entry, nameless);
                self.tick(false);
            }
        }
        self.job
            .update(|snapshot| snapshot.state = JobState::Running);
        self.tick(true);
        Ok(files)
    }

    /// An entry whose result is known without opening it.
    pub(super) fn known_already(
        &mut self,
        tally: &mut Tally,
        at: VfsPath,
        entry: &Entry,
        result: ScanResult,
    ) {
        tally.known += 1;
        self.progress.add_total(0);
        self.progress.files_done += 1;
        tally.add(ScanLine {
            path: at,
            size: entry.size,
            modified: entry.modified,
            result,
        });
    }

    /// `files` files that are known by their number alone, as names a list left out: one line at
    /// `at` for all of them.
    pub(super) fn settled_together(
        &mut self,
        tally: &mut Tally,
        at: VfsPath,
        entry: &Entry,
        files: u64,
    ) {
        if files > 0 {
            self.known_already(tally, at, entry, Reason::Unreadable.into());
            tally.known += files - 1;
            tally.count(Reason::Unreadable, files - 1);
        }
    }
}
