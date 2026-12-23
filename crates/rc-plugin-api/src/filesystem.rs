//! The native side of the `filesystem-plugin` and `connection-plugin` worlds (RC-120-41,
//! RC-130-09): the records of `interface filesystem` and the [`Filesystem`] trait a plugin's logic
//! implements against a [`FilesystemHost`] - a connection's against a [`ConnectionHost`].
//!
//! The plugin has a tree of its own: rCommander lists, reads and changes it as it does a server's,
//! and hands over bytes through sources and sinks, never a path of this machine. Every name, size
//! and time it answers is untrusted (`docs/plugins.md`, "File system (WFX) and connection types").

use serde::{Deserialize, Serialize};

pub use crate::packer::{Entry, EntryKind};
use crate::{Failure, FailureKind, Sink, Source, SourceInfo, secrets::HttpResponse};

/// The most entries one `list` batch may answer; a longer one is refused as a whole.
pub const MAX_LIST_BATCH: usize = 4096;
/// The longest cursor `list` may hand out, in bytes.
pub const MAX_CURSOR_BYTES: usize = 1024;
/// The most options one `ask.choice` offers.
pub const MAX_CHOICES: usize = 16;
/// The largest body one `http-streams.send` carries: a part of an upload, held in memory while it
/// is hashed and signed.
pub const MAX_SEND_BYTES: u64 = 64 * 1024 * 1024;

/// The longest version `stat-version` may answer, in characters.
pub const MAX_VERSION_CHARS: usize = 256;
/// The code a call for one version of a file fails with while another one is there, with the kind
/// `io` (contract 0.10.0, RC-130-13). The contract's own: a plugin uses it for nothing else.
pub const VERSION_CHANGED: &str = "version.changed";

/// Whether `version` is one the contract allows: 1 to [`MAX_VERSION_CHARS`] printable ASCII
/// characters, a space among them.
#[must_use]
pub fn valid_version(version: &str) -> bool {
    (1..=MAX_VERSION_CHARS).contains(&version.len())
        && version.bytes().all(|byte| (0x20..=0x7e).contains(&byte))
}

/// Another version of the file is there than the call was for.
#[must_use]
pub fn version_changed() -> Failure {
    Failure::coded(FailureKind::Io, VERSION_CHANGED)
}

/// Whether `failure` says so. It means that only as the answer of a call for one version.
#[must_use]
pub fn is_version_changed(failure: &Failure) -> bool {
    failure.code() == Some(VERSION_CHANGED)
}

/// How `write` opens its target.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WriteMode {
    /// `exists` when the path is taken.
    CreateNew,
    /// A new file, or an old one replaced.
    Truncate,
    /// Continues the file at its current length.
    Append,
}

/// One batch of a folder.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Listing {
    pub entries: Vec<Entry>,
    /// The cursor of the following batch; `None` at the end.
    pub next: Option<String>,
}

/// What a manifest's `[filesystem] features` may name beside listing and reading. rCommander
/// offers nothing a tree does not name, and never calls for it.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilesystemFeature {
    /// `write` in the modes `create-new` and `truncate`.
    Write,
    /// `write` in the mode `append`: an upload cut short is continued.
    Append,
    /// `rename` of a file.
    Rename,
    /// `rename` of a folder with everything in it.
    RenameFolders,
    Mkdir,
    /// `remove-file` and `remove-dir`.
    Delete,
    SetMtime,
    SetAttributes,
    FreeSpace,
    /// A file written appears whole or not at all, so it is written under its own name, without a
    /// part file.
    WholeWrites,
}

impl FilesystemFeature {
    /// The name the manifest uses.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Write => "write",
            Self::Append => "append",
            Self::Rename => "rename",
            Self::RenameFolders => "rename_folders",
            Self::Mkdir => "mkdir",
            Self::Delete => "delete",
            Self::SetMtime => "set_mtime",
            Self::SetAttributes => "set_attributes",
            Self::FreeSpace => "free_space",
            Self::WholeWrites => "whole_writes",
        }
    }
}

/// A question for the person: a code of the plugin's locales and its placeholders (`ask.prompt`).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Prompt {
    pub code: String,
    pub params: Vec<(String, String)>,
}

/// What a tree of files may ask of its host: the `host`, `source`, `sink`, `settings` and `ask`
/// interfaces of its world.
pub trait FilesystemHost {
    /// Writes a line to rCommander's log; the host caps and masks it.
    fn log(&mut self, level: &str, message: &str);
    fn now_unix_seconds(&mut self) -> u64;
    /// The value of the manifest's setting `name`; `None` for a name it does not declare.
    fn setting(&mut self, name: &str) -> Option<String>;
    /// The name, size and time of the file to write.
    fn info(&mut self, src: Source) -> SourceInfo;
    /// At most 1 MiB of the source from `offset`.
    fn read_at(&mut self, src: Source, offset: u64, length: u32) -> Result<Vec<u8>, Failure>;
    /// At most 1 MiB into the sink at `offset`.
    fn write_at(&mut self, out: Sink, offset: u64, bytes: &[u8]) -> Result<(), Failure>;
    /// Whether the person stopped the job or left the folder.
    fn should_stop(&mut self) -> bool;
    /// `false` when nobody can answer: a call for MCP or a job without a window.
    fn confirm(&mut self, question: &Prompt) -> bool;
    /// The index into `options`; `None` when dismissed or when nobody can answer.
    fn choice(&mut self, question: &Prompt, options: &[Prompt]) -> Option<u32>;
    fn text(&mut self, question: &Prompt, default: Option<&str>) -> Option<String>;
}

/// What a connection has beside it: the form's fields and requests to the one address the person
/// entered. An address is best relative (`/bucket/key`); a redirect is answered, never followed.
/// With `[capabilities] sign` the host signs every request, and one that brings a header of the
/// signature itself is refused.
pub trait ConnectionHost: FilesystemHost {
    /// What the person entered in the form's field `name`.
    fn field(&mut self, name: &str) -> Option<String>;
    fn http(
        &mut self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<HttpResponse, Failure>;
    /// `http` with `length` bytes of `body` from `offset`, at most [`MAX_SEND_BYTES`].
    fn send(
        &mut self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Source,
        offset: u64,
        length: u64,
    ) -> Result<HttpResponse, Failure>;
    /// A GET whose 2xx body goes into `out` from its start, at most `length` bytes.
    fn receive(
        &mut self,
        url: &str,
        headers: &[(String, String)],
        out: Sink,
        length: u64,
    ) -> Result<HttpResponse, Failure>;
}

/// The logic of a tree of files: `interface filesystem`, one method per export, `H` its world's
/// host. A store lives while a panel shows the tree or a job uses it. What a manifest's features do
/// not name is never called, so those methods answer `not-supported` by default.
pub trait Filesystem<H: FilesystemHost + ?Sized> {
    /// One batch of the folder `path`; `cursor` as the batch before handed it out.
    fn list(&mut self, host: &mut H, path: &str, cursor: Option<&str>) -> Result<Listing, Failure>;

    /// The entry at `path`, a link described and not followed; `not-found` when there is none.
    fn stat(&mut self, host: &mut H, path: &str) -> Result<Entry, Failure>;

    /// `length` bytes of the file from `offset` into `out`, to its end when `None`.
    fn read(
        &mut self,
        host: &mut H,
        path: &str,
        offset: u64,
        length: Option<u64>,
        out: Sink,
    ) -> Result<(), Failure>;

    fn write(
        &mut self,
        _host: &mut H,
        _path: &str,
        _mode: WriteMode,
        _src: Source,
    ) -> Result<(), Failure> {
        Err(Failure::new(FailureKind::NotSupported))
    }

    /// `exists` for a taken `new_path` unless `replace`.
    fn rename(
        &mut self,
        _host: &mut H,
        _old_path: &str,
        _new_path: &str,
        _replace: bool,
    ) -> Result<(), Failure> {
        Err(Failure::new(FailureKind::NotSupported))
    }

    /// One level.
    fn mkdir(&mut self, _host: &mut H, _path: &str) -> Result<(), Failure> {
        Err(Failure::new(FailureKind::NotSupported))
    }

    fn remove_file(&mut self, _host: &mut H, _path: &str) -> Result<(), Failure> {
        Err(Failure::new(FailureKind::NotSupported))
    }

    /// An empty folder only.
    fn remove_dir(&mut self, _host: &mut H, _path: &str) -> Result<(), Failure> {
        Err(Failure::new(FailureKind::NotSupported))
    }

    fn set_mtime(&mut self, _host: &mut H, _path: &str, _modified: &str) -> Result<(), Failure> {
        Err(Failure::new(FailureKind::NotSupported))
    }

    fn set_attributes(
        &mut self,
        _host: &mut H,
        _path: &str,
        _attributes: u32,
    ) -> Result<(), Failure> {
        Err(Failure::new(FailureKind::NotSupported))
    }

    fn free_space(&mut self, _host: &mut H, _path: &str) -> Option<u64> {
        None
    }

    /// The version of the file now at `path`; `None` when the plugin does not know one. A plugin
    /// that answers one implements the four methods below as well (contract 0.10.0).
    fn stat_version(&mut self, _host: &mut H, _path: &str) -> Result<Option<String>, Failure> {
        Ok(None)
    }

    /// `length` bytes of `version` from `offset` into `out`, fewer only where it ends;
    /// [`version_changed`] while another one is there.
    fn read_version(
        &mut self,
        _host: &mut H,
        _path: &str,
        _version: &str,
        _offset: u64,
        _length: u64,
        _out: Sink,
    ) -> Result<(), Failure> {
        Err(Failure::new(FailureKind::NotSupported))
    }

    /// [`Self::write`] in the mode [`WriteMode::Truncate`] over a file of `version`.
    fn write_version(
        &mut self,
        _host: &mut H,
        _path: &str,
        _version: &str,
        _src: Source,
    ) -> Result<(), Failure> {
        Err(Failure::new(FailureKind::NotSupported))
    }

    /// [`Self::rename`] onto a file `new_path` of `version`, which it replaces.
    fn rename_version(
        &mut self,
        _host: &mut H,
        _old_path: &str,
        _new_path: &str,
        _version: &str,
    ) -> Result<(), Failure> {
        Err(Failure::new(FailureKind::NotSupported))
    }

    /// [`Self::remove_file`] of a file of `version`.
    fn remove_version(
        &mut self,
        _host: &mut H,
        _path: &str,
        _version: &str,
    ) -> Result<(), Failure> {
        Err(Failure::new(FailureKind::NotSupported))
    }
}
