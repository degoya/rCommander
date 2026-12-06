//! RAR archives, read through an UnRAR program the person installed (RC-120-08). The RAR licence
//! lets no UnRAR code into rCommander (RC-110-05: no UnRAR library, `deny.toml` bans the crates),
//! so the program runs as a process of its own: its technical listing becomes the tree
//! ([`list`]), and an entry is its printed bytes, streamed through the archive's pipe like every
//! other format's ([`run`]). Nothing is shipped and nothing is written: a RAR is read-only.
//!
//! The program is the engine's to name (`archive.unrar_path`, which only a person sets, or the one
//! [`find_unrar`] finds) and runs only on an archive file of this machine
//! ([`ArchiveSettings::for_outer`]). Its arguments are fixed and passed as a list, never through
//! a shell. UnRAR reads `*` and `?` in a name as a mask, so a name with one is not passed. No
//! RAR password is taken: an archive with encrypted names is told from its first bytes, an
//! encrypted entry from the listing, and both are `rar_encrypted`.

mod find;
mod list;
mod run;

use std::{
    collections::HashSet,
    io::{BufRead, BufReader, Read},
    path::{Component, Path},
    thread,
    time::SystemTime,
};

use jiff::{
    civil::DateTime,
    tz::{AmbiguousOffset, TimeZone},
};

pub use find::find_unrar;
pub use list::parse_listing;
use list::{Listed, ListedKind, Parser};

use super::{
    ArchiveSettings,
    pipe::{self, PipeWriter, Pumped, Watch, pump},
    read::readable,
    safety::Budget,
    source::{Source, io_error},
    tree::{Node, RawEntry, RawKind, permission_bits, readonly_mode},
};
use crate::{BackendId, ReadStream, Result, VfsError};

/// Bytes of one listing line read at most; a longer one is no listing of UnRAR's.
const MAX_LINE: usize = 64 * 1024;

impl ArchiveSettings {
    /// These settings for an archive file on `backend`: UnRAR runs only on a file of this
    /// machine, never on a path of a server, a device or another archive.
    #[must_use]
    pub fn for_outer(&self, backend: &BackendId) -> Self {
        let mut settings = self.clone();
        if *backend != BackendId::Local {
            settings.unrar = None;
        }
        settings
    }
}

/// Every entry of the RAR archive `source` names, as UnRAR lists it; a split file of a volume set
/// once.
pub(crate) fn scan(source: &Source, settings: &ArchiveSettings) -> Result<Vec<RawEntry>> {
    let path = source.path();
    let program = program(settings, path)?;
    plain_path(path)?;
    if encrypted_headers(&head(source)?) {
        return Err(VfsError::RarEncrypted {
            path: path.to_path_buf(),
        });
    }
    let (running, stdout) = run::Running::start(run::list(program, path), path)?;
    let mut stdout = BufReader::new(stdout);
    // Entry count and unpacked size only: a volume set's packed sizes lie in volumes the first
    // one's length does not count, so a check against it would refuse every larger set; the
    // listing is UnRAR's reading of the real headers, and each read is held to its listed size.
    let mut budget = Budget::new(&settings.limits, path);
    let mut parser = Parser::default();
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    let mut line = Vec::new();
    let mut add = |listed: Listed, entries: &mut Vec<RawEntry>| -> Result<()> {
        if !seen.insert(listed.name.clone()) {
            return Ok(());
        }
        let entry = raw(listed, entries.len() as u64);
        budget.admit(entry.size, entry.packed)?;
        entries.push(entry);
        Ok(())
    };
    loop {
        line.clear();
        let read = stdout
            .by_ref()
            .take(MAX_LINE as u64 + 1)
            .read_until(b'\n', &mut line)
            .map_err(|error| io_error(error, path))?;
        if read == 0 {
            break;
        }
        if line.len() > MAX_LINE {
            return Err(VfsError::ArchiveDamaged {
                path: path.to_path_buf(),
                reason: "UnRAR printed a line too long for a listing".to_owned(),
            });
        }
        if let Some(listed) = parser.push(&String::from_utf8_lossy(&line)) {
            add(listed, &mut entries)?;
        }
    }
    if let Some(listed) = parser.finish() {
        add(listed, &mut entries)?;
    }
    let status = running
        .wait()
        .map_err(|error| VfsError::from_io(error, path))?;
    // 1 is a warning (a volume that is missing at the end, say): what was listed stands.
    match status.code() {
        Some(0 | 1) => Ok(entries),
        _ => Err(run::status_error(status, path)),
    }
}

/// A stream of the entry `node` at `path` of the RAR archive `archive`, printed by UnRAR. Its
/// process ends with the stream: a reader that goes away kills it.
pub(crate) async fn open_read(
    settings: &ArchiveSettings,
    archive: &Path,
    node: &Node,
    path: &Path,
) -> Result<ReadStream> {
    let (_, size) = readable(node, path, &settings.limits, true)?;
    if node.info.encrypted {
        return Err(VfsError::RarEncrypted {
            path: path.to_path_buf(),
        });
    }
    let member = node.info.stored_name.clone();
    if member.contains(['*', '?']) {
        return Err(masked(path));
    }
    plain_path(archive)?;
    let print = Print {
        command: run::print(program(settings, archive)?, archive, &member),
        archive: archive.to_path_buf(),
        size,
        path: path.to_path_buf(),
    };
    let (writer, reader) = pipe::pair(size);
    thread::Builder::new()
        .name("rc-archive-rar".to_owned())
        .spawn(move || {
            if let Err(error) = print.run(&writer) {
                writer.fail(error);
            }
        })
        .map_err(|error| VfsError::from_io(error, path))?;
    pipe::opened(reader, path).await
}

/// One entry printed into a pipe.
struct Print {
    command: std::process::Command,
    archive: std::path::PathBuf,
    size: u64,
    path: std::path::PathBuf,
}

impl Print {
    fn run(self, writer: &PipeWriter) -> Result<()> {
        let (running, mut stdout) = run::Running::start(self.command, &self.archive)?;
        let watch = Watch::default();
        watch.follow(writer);
        let watching = running.kill_when_gone(watch);
        let pumped = pump(&mut stdout, self.size, writer, &self.path);
        drop(watching);
        drop(stdout);
        match pumped {
            // Nobody reads any more: dropping `running` kills the process.
            Ok(Pumped::Abandoned { .. }) => Ok(()),
            Ok(Pumped::Complete) => {
                let status = running
                    .wait()
                    .map_err(|error| VfsError::from_io(error, &self.path))?;
                if status.success() {
                    Ok(())
                } else {
                    Err(run::status_error(status, &self.path))
                }
            }
            Err(error) => {
                // Too many bytes: the process may still print. Too few: it ended, and its exit
                // code may say why better than the count.
                running.kill();
                let status = running.wait().ok().and_then(|status| status.code());
                Err(match status {
                    Some(11) => VfsError::RarEncrypted { path: self.path },
                    Some(10) => VfsError::NotFound { path: self.path },
                    _ => error,
                })
            }
        }
    }
}

/// The program the settings name, or `unrar_missing`.
fn program<'a>(settings: &'a ArchiveSettings, archive: &Path) -> Result<&'a Path> {
    settings
        .unrar
        .as_deref()
        .ok_or_else(|| VfsError::UnrarMissing {
            path: archive.to_path_buf(),
        })
}

/// Refuses an archive path UnRAR would read as a mask (`*`, `?` in a name; not the `\\?\` of a
/// Windows long path, which is no name).
fn plain_path(archive: &Path) -> Result<()> {
    let masked_name = archive.components().any(|component| {
        matches!(component, Component::Normal(name) if name.to_string_lossy().contains(['*', '?']))
    });
    if masked_name {
        return Err(masked(archive));
    }
    Ok(())
}

fn masked(path: &Path) -> VfsError {
    VfsError::Unsupported {
        path: path.to_path_buf(),
        operation: "reading a RAR name with * or ?, which UnRAR takes as a mask,",
    }
}

/// The first bytes of the archive file.
fn head(source: &Source) -> Result<Vec<u8>> {
    let mut head = Vec::with_capacity(64);
    source
        .stream()?
        .take(64)
        .read_to_end(&mut head)
        .map_err(|error| io_error(error, source.path()))?;
    Ok(head)
}

/// Whether the archive's headers - its names - are encrypted: RAR 5 starts with the archive
/// encryption header (type 4) after its signature; RAR 1.5 to 4 sets `MHD_PASSWORD` (0x0080) in
/// the main header's flags.
pub(super) fn encrypted_headers(head: &[u8]) -> bool {
    if let Some(rest) = head.strip_prefix(b"Rar!\x1A\x07\x01\x00") {
        // The header's CRC32, then its size and its type as variable-length numbers.
        let Some((_, rest)) = vint(rest.get(4..).unwrap_or_default()) else {
            return false;
        };
        return vint(rest).is_some_and(|(kind, _)| kind == 4);
    }
    if let Some(rest) = head.strip_prefix(b"Rar!\x1A\x07\x00") {
        // The main header: its CRC16, its type 0x73, its flags (little-endian).
        return rest.get(2) == Some(&0x73)
            && rest
                .get(3..5)
                .is_some_and(|flags| (u16::from_le_bytes([flags[0], flags[1]]) & 0x0080) != 0);
    }
    false
}

/// A RAR 5 variable-length number: seven bits a byte, the high bit set while more follow.
fn vint(bytes: &[u8]) -> Option<(u64, &[u8])> {
    let mut value = 0_u64;
    for (index, &byte) in bytes.iter().enumerate().take(10) {
        value |= u64::from(byte & 0x7F) << (7 * index);
        if byte & 0x80 == 0 {
            return Some((value, &bytes[index + 1..]));
        }
    }
    None
}

/// A listed entry as the tree takes it, `index` its place in the listing. An entry of unknown
/// size cannot be streamed against its size and is not read.
fn raw(listed: Listed, index: u64) -> RawEntry {
    let kind = match listed.kind {
        ListedKind::File if listed.size.is_none() => RawKind::Other,
        ListedKind::File => RawKind::File,
        ListedKind::Dir => RawKind::Dir,
        ListedKind::Symlink(target) => RawKind::Symlink(target),
        ListedKind::Other => RawKind::Other,
    };
    let mode = listed.mode.map(permission_bits);
    let mut entry = RawEntry::new(listed.name, kind, index);
    if entry.kind == RawKind::File {
        entry.size = listed.size.unwrap_or(0);
        entry.packed = listed.packed;
    }
    entry.modified = listed.modified.and_then(local_time);
    entry.mode = mode;
    entry.readonly = listed.readonly || readonly_mode(mode);
    entry.hidden = listed.hidden;
    entry.encrypted = listed.encrypted;
    entry
}

/// A time UnRAR printed - this machine's local time - as a time: the earlier of two when the
/// clock went back, none when it skipped the hour.
fn local_time(time: DateTime) -> Option<SystemTime> {
    let ambiguous = TimeZone::system().to_ambiguous_timestamp(time);
    match ambiguous.offset() {
        AmbiguousOffset::Gap { .. } => None,
        _ => ambiguous
            .earlier()
            .ok()
            .and_then(|time| SystemTime::try_from(time).ok()),
    }
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
