//! Whether an archive a packer plugin wrote holds what it was told to (RC-120-40), before it takes
//! anybody's place: the archive is listed by a freshly opened store and held against what must be
//! in it - every entry by its name, kind and size, not one missing, not one more. Where the old
//! archive or the sources are about to go, the contents are read back too.
//!
//! Folders are held to the tree, not to the count: a format without entries for folders states
//! them by what lies in them, and one that wants every folder on the way named adds them.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::Arc,
};

use rc_vfs::{ArchiveFs, PluginEntryKind, PluginFormat, PluginItem, ReadStream, VfsError};
use tokio::io::AsyncReadExt as _;

use super::write::{Member, MemberKind};
use crate::{
    OpsError,
    runner::{Runner, Step},
    update::normalize,
};

/// Which contents are read back.
#[derive(Clone, Copy)]
pub(crate) struct Contents<'a> {
    /// The old archive, whose kept entries must hold the same bytes in the new one.
    pub(crate) kept: Option<&'a ArchiveFs>,
    /// The new entries must hold their sources' bytes.
    pub(crate) new: bool,
}

/// What a look at the new archive found, which holds what it should.
#[derive(Default)]
pub(crate) struct Checked {
    /// The sources that hold more than was counted, as those that grew.
    pub(crate) grown: Vec<PathBuf>,
    /// How many kept entries have contents that could not be compared: links, whose target the
    /// contract does not tell, files without a stated size, which are not read, and entries the old
    /// archive does not give whole.
    pub(crate) unread: usize,
}

/// Where a wanted entry's contents come from.
#[derive(Clone, Copy)]
enum Origin<'a> {
    Kept(&'a PluginItem),
    New(&'a Member),
}

/// What tells one file or link from another; the size of a file whose size is stated.
type Key = (String, PluginEntryKind, Option<u64>);

struct Want<'a> {
    name: String,
    kind: PluginEntryKind,
    size: Option<u64>,
    origin: Origin<'a>,
}

/// Everything the new archive must hold.
#[derive(Default)]
pub(crate) struct Wanted<'a>(Vec<Want<'a>>);

/// A stored name as it is compared; empty for the archive's own root (`./`), which is no entry.
fn plain(name: &str) -> String {
    let name = normalize(name);
    if name == "." { String::new() } else { name }
}

/// The folders on the way to `name`, without itself.
fn above(name: &str) -> impl Iterator<Item = &str> {
    name.match_indices('/').map(|(at, _)| &name[..at])
}

impl<'a> Wanted<'a> {
    /// `members` packed anew.
    pub(crate) fn new(members: &'a [Member]) -> Self {
        Self::default().and(members)
    }

    /// The entries `items` of the old archive, kept.
    pub(crate) fn kept(items: impl Iterator<Item = &'a PluginItem>) -> Self {
        Self(
            items
                .map(|item| Want {
                    name: plain(&item.name),
                    kind: item.kind,
                    size: item.size,
                    origin: Origin::Kept(item),
                })
                .collect(),
        )
    }

    /// And `members` packed anew.
    pub(crate) fn and(mut self, members: &'a [Member]) -> Self {
        self.0.extend(members.iter().map(|member| {
            let dir = member.kind == MemberKind::Dir;
            Want {
                name: plain(&member.name),
                kind: if dir {
                    PluginEntryKind::Dir
                } else {
                    PluginEntryKind::File
                },
                size: (!dir).then_some(member.size),
                origin: Origin::New(member),
            }
        }));
        self
    }

    /// Each wanted file with the entry of `found` that stands for it; `None` when `found` is not
    /// exactly what is wanted. Of several entries with one name and size the first wanted is the
    /// first found.
    fn pairs<'f>(&self, found: &'f [PluginItem]) -> Option<Vec<(Origin<'a>, &'f PluginItem)>> {
        let mut files: HashMap<Key, VecDeque<&PluginItem>> = HashMap::new();
        let mut folders: HashSet<String> = HashSet::new();
        let mut paths: HashSet<String> = HashSet::new();
        for item in found {
            // Nothing is ever packed encrypted, and an archive that holds such entries is not
            // changed.
            if item.encrypted {
                return None;
            }
            let name = plain(&item.name);
            paths.extend(above(&name).map(str::to_owned));
            if item.kind == PluginEntryKind::Dir {
                folders.insert(name);
            } else {
                let key = (name, item.kind, item.size);
                files.entry(key).or_default().push_back(item);
            }
        }
        let mut pairs = Vec::new();
        let mut wanted_folders: HashSet<&str> = HashSet::new();
        let mut wanted_paths: HashSet<&str> = HashSet::new();
        for want in &self.0 {
            wanted_paths.extend(above(&want.name));
            if want.kind == PluginEntryKind::Dir {
                wanted_folders.insert(&want.name);
                if !want.name.is_empty()
                    && !folders.contains(&want.name)
                    && !paths.contains(&want.name)
                {
                    return None;
                }
                continue;
            }
            let key = (want.name.clone(), want.kind, want.size);
            let item = files.get_mut(&key)?.pop_front()?;
            pairs.push((want.origin, item));
        }
        let more = files.values().any(|left| !left.is_empty());
        let odd = folders.iter().any(|name| {
            !name.is_empty()
                && !wanted_folders.contains(name.as_str())
                && !wanted_paths.contains(name.as_str())
        });
        (!more && !odd).then_some(pairs)
    }
}

impl Runner {
    /// Lists `temp`, the archive the plugin of `format` wrote for `archive`, and holds it against
    /// `wanted`, its `contents` too where asked; anything else than that is `verify_failed`.
    pub(crate) async fn check_written(
        &mut self,
        archive: &Path,
        temp: &Path,
        format: PluginFormat,
        wanted: &Wanted<'_>,
        contents: Contents<'_>,
    ) -> Result<Checked, Step> {
        let fs = self.plugin_archive(temp, format);
        let checked = self.check_archive(&fs, archive, wanted, contents).await;
        // The file is about to be renamed or removed.
        fs.close_sessions();
        checked
    }

    async fn check_archive(
        &mut self,
        fs: &ArchiveFs,
        archive: &Path,
        wanted: &Wanted<'_>,
        contents: Contents<'_>,
    ) -> Result<Checked, Step> {
        let unverified = || OpsError::VerifyFailed {
            path: archive.to_path_buf(),
        };
        let control = self.job.control.clone();
        let found = match control.or_cancel(fs.plugin_items()).await? {
            Ok(found) => found,
            // An archive over the limits could not be opened again.
            Err(error @ VfsError::ArchiveLimit { .. }) => return Err(error.into()),
            Err(error) => {
                tracing::warn!(
                    code = error.code(),
                    "a packer's new archive cannot be listed"
                );
                return Err(unverified().into());
            }
        };
        let Some(pairs) = wanted.pairs(&found) else {
            tracing::warn!("a packer's new archive does not hold what it was told to");
            return Err(unverified().into());
        };
        // One plugin runs one call at a time: the old archive is read first, then the sources,
        // then the new archive - never two at once.
        let mut expected: HashMap<u64, blake3::Hash> = HashMap::new();
        let mut checked = Checked::default();
        if let Some(old) = contents.kept {
            let (mut kept, unread): (Vec<_>, Vec<_>) = pairs
                .iter()
                .filter_map(|(origin, item)| match origin {
                    Origin::Kept(before) => Some((*before, *item)),
                    Origin::New(_) => None,
                })
                .partition(|(before, _)| {
                    before.kind == PluginEntryKind::File && before.size.is_some()
                });
            checked.unread = unread.len();
            kept.sort_by_key(|(before, _)| before.index);
            old.expect_reads(kept.iter().map(|(before, _)| before.index).collect());
            for (before, item) in kept {
                // An entry that was damaged before can be compared with nothing.
                match self.item_hash(old, before).await? {
                    Some(hash) => {
                        expected.insert(item.index, hash);
                    }
                    None => checked.unread += 1,
                }
            }
            old.close_sessions();
        }
        if contents.new {
            for (origin, item) in &pairs {
                let Origin::New(member) = origin else {
                    continue;
                };
                let (hash, more) = self.source_hash(member).await?;
                expected.insert(item.index, hash);
                if more {
                    checked.grown.push(member.path.clone());
                }
            }
        }
        let read: Vec<&PluginItem> = found
            .iter()
            .filter(|item| expected.contains_key(&item.index))
            .collect();
        fs.expect_reads(read.iter().map(|item| item.index).collect());
        for item in read {
            let hash = self.item_hash(fs, item).await?;
            if hash != expected.get(&item.index).copied() {
                tracing::warn!("an entry of a packer's new archive holds other contents");
                return Err(unverified().into());
            }
        }
        Ok(checked)
    }

    /// The hash of the entry `item`; `None` when it cannot be read whole.
    async fn item_hash(
        &mut self,
        fs: &ArchiveFs,
        item: &PluginItem,
    ) -> Result<Option<blake3::Hash>, Step> {
        self.checkpoint().await?;
        let control = self.job.control.clone();
        let Ok(stream) = control.or_cancel(fs.read_plugin_item(item)).await? else {
            return Ok(None);
        };
        match self.hash(stream, item.size.unwrap_or(0)).await? {
            Ok((hash, true, false)) => Ok(Some(hash)),
            _ => Ok(None),
        }
    }

    /// The hash of the counted size of the file `member` comes from, and whether it holds more.
    async fn source_hash(&mut self, member: &Member) -> Result<(blake3::Hash, bool), Step> {
        self.checkpoint().await?;
        self.admit(&member.path).await?;
        let src = Arc::clone(&self.src);
        let control = self.job.control.clone();
        if let Some(versions) = src.versions() {
            // An empty file was not opened to be packed, so its version is not known yet: a move
            // removes only the one that is looked at here (RC-130-28).
            let known = self.sources.known(versions, &member.path);
            control.or_cancel(known).await??;
        }
        let stream = control.or_cancel(src.open_read(&member.path)).await??;
        let read = self.hash(stream, member.size).await?;
        let (hash, whole, more) = read.map_err(|error| OpsError::from_io(error, &member.path))?;
        if !whole {
            return Err(OpsError::VerifyFailed {
                path: member.path.clone(),
            }
            .into());
        }
        Ok((hash, more))
    }

    /// The hash of the first `size` bytes of `stream`, whether it had that many, and whether it
    /// has more.
    async fn hash(
        &mut self,
        mut stream: ReadStream,
        size: u64,
    ) -> Result<std::io::Result<(blake3::Hash, bool, bool)>, Step> {
        let control = self.job.control.clone();
        let mut hasher = blake3::Hasher::new();
        let mut buffer = vec![0_u8; self.buffer_size];
        let mut left = size;
        loop {
            self.checkpoint().await?;
            let read = match control.or_cancel(stream.read(&mut buffer)).await? {
                Ok(read) => read,
                Err(error) => return Ok(Err(error)),
            };
            let taken = usize::try_from(left).unwrap_or(usize::MAX).min(read);
            hasher.update(&buffer[..taken]);
            left -= taken as u64;
            if read == 0 || read > taken {
                return Ok(Ok((hasher.finalize(), left == 0, read > taken)));
            }
        }
    }
}

#[cfg(test)]
#[path = "plugin_check_tests.rs"]
mod tests;
