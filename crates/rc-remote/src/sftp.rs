//! SFTP as a [`rc_vfs::Vfs`], on russh-sftp over the channels of an SSH session (RC-060-02).
//!
//! [`SftpVfs::connect`] takes two channels of one [`crate::SshSession`] - the engine opens them
//! with `Engine::ssh_channel`, so SFTP shares the connection with the terminal and commands - and
//! starts the `sftp` subsystem on each: one carries the requests on names (listings, `stat`,
//! `mkdir`, `rename`, removals, attributes), the other the file streams, so a long transfer never
//! holds up a listing. The home directory (`realpath(".")`) is read once and is where a panel
//! starts. Whether the server folds case is probed once on the home directory (`case.rs`,
//! [`SftpCase`]), unless the caller says.
//!
//! Paths are absolute POSIX paths on the server, whatever the local platform writes; `..` is not
//! resolved here and a name holding NUL is refused before it is sent.
//!
//! **The server is not trusted.** A listing is hostile input: a name that is empty, `.`, `..`,
//! or holds `/`, `\`, NUL, CR or LF is not an entry of the directory and is dropped; a directory
//! may list at most [`SftpLimits::max_entries`] names, and the whole listing must end within
//! [`SftpLimits::listing_timeout`]. Every request waits at most
//! [`SftpLimits::request_timeout`] (`sftp_timeout`); a closed channel is `connection_lost`, and
//! the backend then counts as closed ([`SftpVfs::is_closed`]) so the engine opens a new one - also
//! when a file stream finds the channel closed (`stream.rs`), so an interrupted transfer resumes on
//! a new session (RC-060-07). The server's own error texts never reach a message.
//!
//! As root (RC-120-78, `root.rs`) the same protocol runs over two `exec` channels on which `sudo`
//! started the server's `sftp-server`.
//!
//! A file copied within one server is copied by the server itself where it offers `copy-data`
//! (`server_copy.rs`, RC-130-87).
//!
//! The user's `authorized_keys` gets one line for a key made here (`authorized_keys.rs`, RC-130-82).
//!
//! An upload creates its file owner-only (`0600`) and gives it [`SftpLimits::upload_mode`] only
//! once it is complete (RC-080-67): while the transfer runs, nobody else on the server reads it,
//! whatever the server's umask. A file that exists keeps its rights; the copy's `preserve` sets
//! the source's afterwards where it keeps them.

mod authorized_keys;
mod case;
mod change;
mod error;
mod listing;
mod offers;
mod owner;
pub(crate) mod path;
mod root;
mod server_copy;
mod stream;
mod vfs;

use std::time::Duration;

pub use authorized_keys::{
    KeyLook, KeyPlace, KeyStop, KeyTrouble, KeyWritten, MAX_AUTHORIZED_KEYS,
};
pub use case::SftpCase;
pub use error::{SFTP_LISTING_TOO_LARGE, SFTP_PROTOCOL, SFTP_TIMEOUT, SFTP_UNAVAILABLE, SftpError};
pub use root::{
    ROOT_PASSWORD_NEEDED, ROOT_WRONG_PASSWORD, RootChannel, RootError, ServerPath, start_as_root,
};
pub use vfs::SftpVfs;

/// How long one request may wait for its answer unless the caller says otherwise.
pub const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a whole listing may take unless the caller says otherwise: the local file systems'
/// limit.
pub use rc_vfs::DEFAULT_LISTING_TIMEOUT;
/// How many names one directory may list unless the caller says otherwise.
const DEFAULT_MAX_ENTRIES: usize = crate::listed_name::MAX_ENTRIES;
/// The rights a completed upload gets unless the caller says otherwise: `rw-r--r--`.
pub const DEFAULT_UPLOAD_MODE: u32 = 0o644;

/// The bounds a server is held to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SftpLimits {
    /// The longest wait for one answer; whole seconds, at least one.
    pub request_timeout: Duration,
    /// The longest a listing may take, however many answers it needs.
    pub listing_timeout: Duration,
    /// The most names one directory may list, the dropped ones included.
    pub max_entries: usize,
    /// The rights a file an upload created gets once it is complete; `0o600` keeps it
    /// owner-only.
    pub upload_mode: u32,
}

impl Default for SftpLimits {
    fn default() -> Self {
        Self {
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            listing_timeout: DEFAULT_LISTING_TIMEOUT,
            max_entries: DEFAULT_MAX_ENTRIES,
            upload_mode: DEFAULT_UPLOAD_MODE,
        }
    }
}

impl SftpLimits {
    /// The request timeout in whole seconds, as russh-sftp takes it.
    pub(crate) fn request_secs(&self) -> u64 {
        self.request_timeout.as_secs().max(1)
    }
}
