//! The virtual file system: one [`Vfs`] trait every panel, operation and MCP tool works
//! against, whatever holds the files.
//!
//! A location is a [`VfsPath`]: the [`BackendId`] that names the file system and the path inside
//! it. The engine keeps one `Arc<dyn Vfs>` per backend and hands it the `path` part; a backend
//! never sees another backend's paths. [`LocalFs`] covers the machine - and WSL distributions on
//! Windows, which are plain UNC shares (`\\wsl.localhost\<distro>\...`, see [`wsl_unc_path`]);
//! [`wsl`] finds the installed distributions. [`ArchiveFs`] is the inside of an archive file on
//! any backend; a RAR archive's through an UnRAR program the person installed ([`find_unrar`]).
//! A remote backend carries the id of its connection: FTP and FTPS ([`BackendId::Ftp`]) and SFTP
//! ([`BackendId::Sftp`]), both served by `rc-remote`.
//! Every backend passes the same [`conformance`] suite (the `conformance` feature); a read-only
//! one, such as an archive, its read-only part. `MemoryFs` (the `memory` feature) is a whole file
//! system in memory for the tests of crates that work against [`Vfs`]; `testing` (the same
//! feature) has what such tests wrap a backend with. [`TimeoutFs`] holds any
//! backend to a time limit and lets its waiting calls be stopped: a share that does not answer
//! never holds the caller (RC-080-04). [`Vfs::copy_file`] copies a file through the operating
//! system's own call where the backend has one - the local disk's `CopyFileExW` and
//! `copy_file_range` -, watched by a [`CopyWatch`] (RC-110-65). A portable device (a phone over MTP) is
//! [`BackendId::Device`] on Windows, a gvfs folder on the local backend on Linux ([`device`],
//! RC-100-61).

mod archive;
#[cfg(any(test, feature = "conformance"))]
pub mod conformance;
mod copy_watch;
mod device;
mod entry;
mod error;
mod listed_name;
mod local;
#[cfg(any(test, feature = "memory"))]
mod memory;
mod paths;
mod props;
mod read;
mod recover;
mod system_folder;
#[cfg(any(test, feature = "memory"))]
pub mod testing;
mod timeout;
mod times;
mod tree;
mod versions;
mod vfs;
mod work;
pub mod wsl;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// UnRAR's technical listing read into entries: public for the fuzz target `rar_listing` only.
#[doc(hidden)]
pub use archive::parse_rar_listing;
pub use archive::{
    ARCHIVE_SESSION_HOLD, ArchiveEntryInfo, ArchiveFormat, ArchiveFs, ArchiveItem, ArchiveLimits,
    ArchivePassword, ArchiveSettings, ArchiveStamp, Compression, LeftOut, PluginArchive,
    PluginChange, PluginEntry, PluginEntryKind, PluginEntryOut, PluginEntryOuts, PluginFormat,
    PluginFormatInfo, PluginItem, PluginMember, PluginPackers, PluginSlot, PluginSource,
    PluginSources, PluginTarget, PluginWrite, TarHeaderRoom, TarMetered, UnsafeName,
    check_sevenz_block, check_sevenz_header, detect_format, detect_format_with,
    detect_format_within, find_unrar,
};
pub use copy_watch::CopyWatch;
pub use device::{DeviceFs, DeviceHub, PortableDevice, system_hub};
pub use entry::{
    Attributes, Capabilities, Entry, EntryKind, Listed, Owner, SetAttributes, TargetKind,
    WindowsFlags, unix_seconds, unix_time,
};
pub use error::{PluginWords, Result, VfsError};
pub use listed_name::safe_listed_name;
pub use local::cloud::only_in_cloud;
pub use local::space::disk_space;
pub use local::{LocalFs, umask};
#[cfg(any(test, feature = "memory"))]
pub use memory::MemoryFs;
pub use paths::{
    NetworkPath, WslPath, case_sensitive_at, drive_letter, long_path, network_path, parse_wsl_unc,
    strip_verbatim, wsl_unc_path,
};
pub use props::{Details, FileId, LinkKind, LinkKinds, PropertyCapabilities, PropertyChange};
pub use read::read_within;
pub use system_folder::{DEFAULT_SYSTEM_ROOT, system32, system32_from_env};
pub use timeout::{
    DEFAULT_LISTING_TIMEOUT, DEFAULT_REQUEST_TIMEOUT, IoCancel, TimeoutFs, Timeouts,
};
pub use times::{dos_time, file_time, local_civil_time};
pub use tree::TreeFeatures;
pub use versions::{FILE_CHANGED, FileVersion, FileVersions};
pub use vfs::{ReadSeek, ReadStream, SeekStream, Settled, Vfs, WriteMode, WriteStream};
pub use wsl::{WslCatalog, WslDistro, windows_build};

/// Which file system a [`VfsPath`] lives on.
///
/// One variant per backend; a remote backend will carry the id of its connection.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum BackendId {
    /// The machine's own file systems, network shares and, on Windows, WSL distributions.
    Local,
    /// A [`MemoryFs`] of a test, by number: tests that need two non-local backends.
    #[cfg(any(test, feature = "memory"))]
    Memory(u32),
    /// The inside of an archive file, which lies on another backend.
    Archive {
        /// Where the archive file is.
        outer: Box<VfsPath>,
        /// What kind of archive it is.
        format: ArchiveFormat,
    },
    /// An FTP or FTPS server: the connection of the connection tree that reaches it. Shown as
    /// `ftp://<connection name>/<path>`; the path is absolute on the server.
    Ftp {
        /// The connection's id in `rcommander.db`.
        connection_id: i64,
    },
    /// An SSH server's file system over SFTP: the SSH connection of the connection tree that
    /// reaches it. Shown as `sftp://<connection name>/<path>`; the path is absolute (POSIX) on
    /// the server.
    Sftp {
        /// The connection's id in `rcommander.db`.
        connection_id: i64,
        /// The same server's files as root, over `sudo` (RC-120-78): a backend of its own.
        #[serde(default, skip_serializing_if = "is_login")]
        root: bool,
    },
    /// A portable device (MTP) through Windows Portable Devices: `/` is the device, its storages
    /// the top folders ([`DeviceFs`], RC-100-61).
    Device {
        /// The device's WPD id.
        device: String,
    },
    /// The tree of a file-system plugin, or of a connection of a connection plugin (RC-120-41,
    /// RC-130-09). Shown as `<scheme>:///<path>` and `<scheme>://<connection name>/<path>`, the
    /// scheme from the plugin's manifest; the path is absolute in the plugin's tree.
    Plugin {
        /// The plugin's id, as its manifest has it.
        plugin: String,
        /// The connection's id in `rcommander.db`; `None` for a file-system plugin's one tree.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        connection_id: Option<i64>,
    },
}

/// The login's own files, which a stored location does not mention.
#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes the field by reference"
)]
fn is_login(root: &bool) -> bool {
    !root
}

impl BackendId {
    /// The files of the SSH connection `connection_id` as its login sees them.
    #[must_use]
    pub const fn sftp(connection_id: i64) -> Self {
        Self::Sftp {
            connection_id,
            root: false,
        }
    }

    /// Whether this is a server's file system as root, or an archive on one.
    #[must_use]
    pub fn is_root(&self) -> bool {
        match self {
            Self::Sftp { root, .. } => *root,
            Self::Archive { outer, .. } => outer.backend.is_root(),
            _ => false,
        }
    }

    /// Whether this is a server's file system, over SFTP or FTP.
    #[must_use]
    pub fn is_server(&self) -> bool {
        matches!(self, Self::Sftp { .. } | Self::Ftp { .. })
    }

    /// Whether this is a plugin's tree, with or without a connection.
    #[must_use]
    pub fn is_plugin(&self) -> bool {
        matches!(self, Self::Plugin { .. })
    }

    /// The id of the connection that reaches this backend: a server's, over SFTP or FTP; `None`
    /// for every other backend, a plugin's connection included - its id is in the variant.
    #[must_use]
    pub fn connection_id(&self) -> Option<i64> {
        match self {
            Self::Sftp { connection_id, .. } | Self::Ftp { connection_id } => Some(*connection_id),
            _ => None,
        }
    }
}

/// A location: the backend and the path inside it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct VfsPath {
    /// The file system the path belongs to.
    pub backend: BackendId,
    /// The path as that backend understands it.
    pub path: PathBuf,
}

impl VfsPath {
    /// A path on the local file system.
    #[must_use]
    pub fn local(path: impl Into<PathBuf>) -> Self {
        Self {
            backend: BackendId::Local,
            path: path.into(),
        }
    }

    /// The location `path` inside the archive file `outer` (`/` is the archive's root).
    #[must_use]
    pub fn archive(outer: VfsPath, format: ArchiveFormat, path: impl Into<PathBuf>) -> Self {
        Self {
            backend: BackendId::Archive {
                outer: Box::new(outer),
                format,
            },
            path: path.into(),
        }
    }

    /// The child `name` of this location, on the same backend.
    #[must_use]
    pub fn join(&self, name: impl AsRef<std::path::Path>) -> Self {
        Self {
            backend: self.backend.clone(),
            path: self.path.join(name),
        }
    }

    /// The last part of the path as text, lossily; `None` for a root or a path that ends in
    /// `..`.
    #[must_use]
    pub fn file_name(&self) -> Option<String> {
        self.path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
    }

    /// The parent location: at the root of an archive the directory that holds the archive
    /// file, as `..` leaves an archive in Total Commander; `None` at the root of any other
    /// backend.
    #[must_use]
    pub fn parent(&self) -> Option<Self> {
        match (self.path.parent(), &self.backend) {
            (Some(parent), _) => Some(Self {
                backend: self.backend.clone(),
                path: parent.to_path_buf(),
            }),
            (None, BackendId::Archive { outer, .. }) => outer.parent(),
            (None, _) => None,
        }
    }
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
