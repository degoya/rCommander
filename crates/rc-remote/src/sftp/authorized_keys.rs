//! One line for the user's `~/.ssh/authorized_keys` (RC-130-82): how the public half of a key
//! gets onto a server so the key signs in.
//!
//! **Nothing on the server is ever replaced, cut short, rewritten or given other rights.** The
//! only changes are a missing `~/.ssh` made with 0700, a missing `authorized_keys` made with 0600
//! (the rights in the request that makes it, not afterwards) and one appended line, in one write.
//! The home directory is the one the server names (`realpath(".")`); one it does not name is a
//! stop, never a guess.
//!
//! What is there is looked at first, links as links. A link, something of the wrong kind, another
//! owner than the home directory's, rights for the group or others to write, rights the server
//! does not tell and a file over [`MAX_AUTHORIZED_KEYS`] are a [`KeyStop`]: a person looks at that
//! and enters the line by hand. The home directory itself is held to the same rights, as `sshd`
//! holds it (`StrictModes`): whoever may write there can put another `.ssh` in its place.
//!
//! A key that is there already - the same type and the same key, whatever its options and its
//! comment - is not written again. A write that broke off leaves at worst an unfinished line of
//! our own at the end; the next attempt does not take it for the key and starts on a new line.

use std::path::{Path, PathBuf};

use rc_vfs::{Result, VfsError};
use russh_sftp::{
    client::error::Error,
    protocol::{FileAttributes, OpenFlags, SftpHandle},
};
use serde::{Deserialize, Serialize};
use tokio::time::timeout;

use super::{
    SftpError, SftpVfs,
    error::{is_eof, is_no_such_file},
    path::wire_path,
};

/// The largest `authorized_keys` read, in bytes; a larger one is a [`KeyStop`].
pub const MAX_AUTHORIZED_KEYS: usize = 1024 * 1024;

/// What the file may have grown by when it is read back: our line and somebody else's.
const GROWTH: usize = 64 * 1024;
/// How much one request reads.
const BLOCK: u32 = 32 * 1024;
/// The rights `~/.ssh` is made with.
const FOLDER_MODE: u32 = 0o700;
/// The rights `authorized_keys` is made with.
const FILE_MODE: u32 = 0o600;
/// The bits that let the group or others write.
const OTHERS_WRITE: u32 = 0o022;
/// The bits of a mode that say what kind of entry it is.
const KIND_BITS: u32 = 0o170_000;

/// Which of the three entries a [`KeyStop`] is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyPlace {
    Home,
    Folder,
    File,
}

impl KeyPlace {
    /// As a person writes it.
    #[must_use]
    pub fn path(self) -> &'static str {
        match self {
            Self::Home => "~",
            Self::Folder => "~/.ssh",
            Self::File => "~/.ssh/authorized_keys",
        }
    }
}

/// Why rCommander keeps its hands off an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyTrouble {
    /// A symbolic link.
    Link,
    /// Not a directory, or not a regular file.
    WrongKind,
    /// Another owner than the home directory's.
    OtherOwner,
    /// The group or others may write.
    OpenToOthers,
    /// The server does not name the entry, or not its owner and rights.
    Unknown,
    /// Larger than [`MAX_AUTHORIZED_KEYS`].
    TooLarge,
}

/// An entry on the way to `authorized_keys` that stops the write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyStop {
    pub place: KeyPlace,
    pub trouble: KeyTrouble,
}

/// What a look at the server found; nothing was changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyLook {
    /// The key is not there and can be appended.
    Absent,
    /// A line with the key is there.
    Present,
    /// The line must be entered by hand, if it is not there.
    Stop(KeyStop),
}

/// What became of the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyWritten {
    /// Appended, and read back.
    Added,
    /// It was there; nothing was written.
    Present,
    /// Nothing was written.
    Stop(KeyStop),
    /// The server took the write, or refused it, and the line is not there.
    Refused,
    /// The connection broke off, or the file could not be read back: the line may be there.
    Unknown,
}

/// Why a step ended early.
enum Halt {
    Stop(KeyStop),
    Failed(VfsError),
}

impl From<KeyStop> for Halt {
    fn from(stop: KeyStop) -> Self {
        Self::Stop(stop)
    }
}

impl From<VfsError> for Halt {
    fn from(error: VfsError) -> Self {
        Self::Failed(error)
    }
}

/// The two entries below the home directory, looked at.
struct Places {
    folder: PathBuf,
    file: PathBuf,
    /// The home directory's owner.
    owner: u32,
    folder_there: bool,
    file_there: bool,
}

impl SftpVfs {
    /// Looks whether `line`'s key is in the user's `authorized_keys`, and whether it could be
    /// appended. Changes nothing.
    ///
    /// # Errors
    ///
    /// The session fails, the server refuses a look, or `line` is no `authorized_keys` line.
    pub async fn look_for_key(&self, line: &str) -> Result<KeyLook> {
        match self.look_for(line).await {
            Ok(true) => Ok(KeyLook::Present),
            Ok(false) => Ok(KeyLook::Absent),
            Err(Halt::Stop(stop)) => Ok(KeyLook::Stop(stop)),
            Err(Halt::Failed(error)) => Err(error),
        }
    }

    /// Appends `line` to the user's `authorized_keys` unless its key is there; everything is
    /// looked at again right before.
    ///
    /// # Errors
    ///
    /// As [`SftpVfs::look_for_key`]; the line was not written then.
    pub async fn append_key(&self, line: &str) -> Result<KeyWritten> {
        match self.append(line).await {
            Ok(written) => Ok(written),
            Err(Halt::Stop(stop)) => Ok(KeyWritten::Stop(stop)),
            Err(Halt::Failed(error)) => Err(error),
        }
    }

    async fn look_for(&self, line: &str) -> Result<bool, Halt> {
        let key = key_of(line)?;
        let places = self.places().await?;
        if !places.file_there {
            return Ok(false);
        }
        let handle = self
            .open_keys(&places, OpenFlags::READ, FileAttributes::empty())
            .await?;
        let found = self.keys_in(&handle, &places).await;
        self.close_keys(&handle).await;
        Ok(holds(&found?, key))
    }

    async fn append(&self, line: &str) -> Result<KeyWritten, Halt> {
        let key = key_of(line)?;
        let places = self.places().await?;
        if !places.folder_there {
            let wire = wire_path(&places.folder)?;
            self.unless_gone(self.raw.mkdir(wire, rights(FOLDER_MODE)))
                .await
                .map_err(|error| self.fail(error, &places.folder))?;
            // What was made counts no more than what is found.
            self.folder_there(&places.folder, places.owner).await?;
        }
        let mut flags = OpenFlags::READ | OpenFlags::WRITE | OpenFlags::APPEND;
        let mut attrs = FileAttributes::empty();
        if !places.file_there {
            flags |= OpenFlags::CREATE | OpenFlags::EXCLUDE;
            attrs = rights(FILE_MODE);
        }
        let handle = self.open_keys(&places, flags, attrs).await?;
        let written = self.append_through(&handle, &places, line, key).await;
        self.close_keys(&handle).await;
        written
    }

    /// Reads the open file, appends `line` in one write unless its key is there, and reads the
    /// file again.
    async fn append_through(
        &self,
        handle: &SftpHandle,
        places: &Places,
        line: &str,
        key: (&str, &str),
    ) -> Result<KeyWritten, Halt> {
        let before = self.keys_in(handle, places).await?;
        if holds(&before, key) {
            return Ok(KeyWritten::Present);
        }
        let mut data = Vec::with_capacity(line.len() + 2);
        if before.last().is_some_and(|last| *last != b'\n') {
            data.push(b'\n');
        }
        data.extend_from_slice(line.trim().as_bytes());
        data.push(b'\n');
        // The handle appends; a server that takes the offset at its word writes at the end too.
        let end = before.len() as u64;
        if let Err(error) = self.unless_gone(self.raw.write(handle, end, data)).await
            && SftpError::of_client(&error, self.limits.request_secs()).is_some()
        {
            // The answer is missing, not the write: it may have arrived. `fail` marks the
            // backend closed.
            let _ = self.fail(error, &places.file);
            return Ok(KeyWritten::Unknown);
        }
        // Taken or refused, a full disk included: the file says what is there.
        let after = self.read_keys(handle, MAX_AUTHORIZED_KEYS + GROWTH).await;
        Ok(match after {
            Ok(Some(after)) if holds(&after, key) => KeyWritten::Added,
            Ok(Some(_)) => KeyWritten::Refused,
            Ok(None) => KeyWritten::Unknown,
            Err(error) => {
                let _ = self.fail(error, &places.file);
                KeyWritten::Unknown
            }
        })
    }

    /// The home directory, `.ssh` and `authorized_keys`, each looked at as itself.
    async fn places(&self) -> Result<Places, Halt> {
        if self.root {
            return Err(Halt::Failed(VfsError::Unsupported {
                path: self.home().to_path_buf(),
                operation: "a key for the files of root",
            }));
        }
        let unknown = KeyStop {
            place: KeyPlace::Home,
            trouble: KeyTrouble::Unknown,
        };
        let home = self.named_home().await?.ok_or(unknown)?;
        let found = self.entry(&home).await?.ok_or(unknown)?;
        // The home directory's owner is the user every other entry is held to.
        let owner = found.uid.ok_or(unknown)?;
        judge(&found, true, owner, KeyPlace::Home)?;

        let folder = home.join(".ssh");
        let file = folder.join("authorized_keys");
        let folder_there = self.folder_there(&folder, owner).await?;
        let file_there = match self.entry(&file).await? {
            Some(found) if folder_there => {
                judge(&found, false, owner, KeyPlace::File)?;
                true
            }
            _ => false,
        };
        Ok(Places {
            folder,
            file,
            owner,
            folder_there,
            file_there,
        })
    }

    /// Whether `.ssh` is there; one that is not the user's own directory is a stop.
    async fn folder_there(&self, folder: &Path, owner: u32) -> Result<bool, Halt> {
        match self.entry(folder).await? {
            Some(found) => {
                judge(&found, true, owner, KeyPlace::Folder)?;
                Ok(true)
            }
            None => Ok(false),
        }
    }

    /// The home directory the server names; `None` for an answer that is no plain absolute path.
    async fn named_home(&self) -> Result<Option<PathBuf>> {
        let named = self
            .unless_gone(self.raw.realpath("."))
            .await
            .map_err(|error| self.fail(error, Path::new("/")))?;
        Ok(named
            .files
            .first()
            .map(|file| file.filename.as_str())
            .filter(|named| !named.chars().any(char::is_control))
            .and_then(crate::wire::from_wire))
    }

    /// What is at `path`, a link as the link.
    async fn entry(&self, path: &Path) -> Result<Option<FileAttributes>> {
        let wire = wire_path(path)?;
        match self.unless_gone(self.raw.lstat(wire)).await {
            Ok(found) => Ok(Some(found.attrs)),
            Err(error) if is_no_such_file(&error) => Ok(None),
            Err(error) => Err(self.fail(error, path)),
        }
    }

    async fn open_keys(
        &self,
        places: &Places,
        flags: OpenFlags,
        attrs: FileAttributes,
    ) -> Result<SftpHandle> {
        let wire = wire_path(&places.file)?;
        self.unless_gone(self.raw.open(wire, flags, attrs))
            .await
            .map(|opened| opened.handle)
            .map_err(|error| self.fail(error, &places.file))
    }

    /// Closes the file; a session that is gone closed it already.
    async fn close_keys(&self, handle: &SftpHandle) {
        if !self.is_closed() {
            let _ = self.unless_gone(self.raw.close(handle)).await;
        }
    }

    /// The content of the open file, which is held to the same rules as what `lstat` saw.
    async fn keys_in(&self, handle: &SftpHandle, places: &Places) -> Result<Vec<u8>, Halt> {
        let found = self
            .unless_gone(self.raw.fstat(handle))
            .await
            .map_err(|error| self.fail(error, &places.file))?;
        judge(&found.attrs, false, places.owner, KeyPlace::File)?;
        let read = self.read_keys(handle, MAX_AUTHORIZED_KEYS).await;
        match read.map_err(|error| self.fail(error, &places.file))? {
            Some(content) => Ok(content),
            None => Err(Halt::Stop(KeyStop {
                place: KeyPlace::File,
                trouble: KeyTrouble::TooLarge,
            })),
        }
    }

    /// The open file from its first byte; `None` when it holds more than `most` bytes.
    async fn read_keys(&self, handle: &SftpHandle, most: usize) -> Result<Option<Vec<u8>>, Error> {
        let whole = async {
            let mut content = Vec::new();
            loop {
                let offset = content.len() as u64;
                match self.unless_gone(self.raw.read(handle, offset, BLOCK)).await {
                    Ok(block) if block.data.is_empty() => return Ok(Some(content)),
                    Ok(block) => content.extend_from_slice(&block.data),
                    Err(error) if is_eof(&error) => return Ok(Some(content)),
                    Err(error) => return Err(error),
                }
                if content.len() > most {
                    return Ok(None);
                }
            }
        };
        match timeout(self.limits.listing_timeout, whole).await {
            Ok(read) => read,
            Err(_) => Err(Error::Timeout),
        }
    }
}

fn rights(mode: u32) -> FileAttributes {
    FileAttributes {
        permissions: Some(mode),
        ..FileAttributes::empty()
    }
}

/// Holds an entry to being the user's own directory (`folder`) or regular file that nobody else
/// may write.
fn judge(found: &FileAttributes, folder: bool, owner: u32, place: KeyPlace) -> Result<(), KeyStop> {
    let stop = |trouble| Err(KeyStop { place, trouble });
    let (Some(mode), Some(uid)) = (found.permissions, found.uid) else {
        return stop(KeyTrouble::Unknown);
    };
    if mode & KIND_BITS == 0 {
        return stop(KeyTrouble::Unknown);
    }
    if found.is_symlink() {
        return stop(KeyTrouble::Link);
    }
    let right = if folder {
        found.is_dir()
    } else {
        found.is_regular()
    };
    if !right {
        return stop(KeyTrouble::WrongKind);
    }
    if uid != owner {
        return stop(KeyTrouble::OtherOwner);
    }
    if mode & OTHERS_WRITE != 0 {
        return stop(KeyTrouble::OpenToOthers);
    }
    Ok(())
}

/// The type and the key of an `authorized_keys` line without options, one line of printable
/// ASCII.
fn key_of(line: &str) -> Result<(&str, &str)> {
    let plain = line.bytes().all(|b| b == b' ' || b.is_ascii_graphic());
    let mut words = line.split(' ');
    match (words.next(), words.next()) {
        (Some(kind), Some(key)) if plain && !kind.is_empty() && !key.is_empty() => Ok((kind, key)),
        _ => Err(VfsError::InvalidPath {
            path: PathBuf::from(KeyPlace::File.path()),
            reason: "not a line for this file",
        }),
    }
}

/// Whether one line of `content` carries `key`, after options or without them.
fn holds(content: &[u8], key: (&str, &str)) -> bool {
    content.split(|byte| *byte == b'\n').any(|line| {
        let line = String::from_utf8_lossy(line);
        let line = line.trim();
        !line.starts_with('#') && (starts_with(line, key) || starts_with(after_options(line), key))
    })
}

fn starts_with(text: &str, (kind, key): (&str, &str)) -> bool {
    let mut words = text.split_ascii_whitespace();
    words.next() == Some(kind) && words.next() == Some(key)
}

/// What follows the options of `line`: they end at the first blank outside quotes, and `\"` is no
/// quote, as `sshd` reads them.
fn after_options(line: &str) -> &str {
    let mut quoted = false;
    let mut escaped = false;
    for (at, letter) in line.char_indices() {
        match letter {
            '"' if !escaped => quoted = !quoted,
            ' ' | '\t' if !quoted => return line[at..].trim_start(),
            _ => {}
        }
        escaped = letter == '\\';
    }
    ""
}

#[cfg(test)]
#[path = "authorized_keys_tests.rs"]
mod tests;
