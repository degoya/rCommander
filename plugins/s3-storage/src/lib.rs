//! rCommander's bundled S3 storage (RC-130-10): the buckets of S3-compatible object storage as a
//! tree of files.
//!
//! - **The host signs, the plugin describes.** Every address here is relative and path-style
//!   (`/bucket/key`), so requests go to the one address the person entered; there is no key, no
//!   signature and no date in this crate.
//! - **A key is a path or it is not shown.** Object storage knows no folders, only keys with `/`
//!   in them. A key that is no path here (`a//b`, `../x`, a control character) is left out and
//!   counted, never shown under another name.
//! - **A file is whole or not there.** What is larger than one part goes up as a multipart upload,
//!   and one that does not complete is aborted: its parts would be invisible and paid for.
//! - **The server's word is not trusted.** Its XML is read without entities and within limits
//!   (`xml.rs`), and an error inside a `200` is an error (`request.rs`).
//!
//! `guest.rs` translates the logic into the contract.

mod answers;
mod errors;
#[cfg(target_arch = "wasm32")]
mod guest;
mod list;
mod multipart;
mod object;
mod path;
mod read;
mod rename;
mod request;
mod time;
pub mod types;
mod versions;
mod write;
mod xml;

#[cfg(test)]
mod test_support;

use types::{Entry, Failure, Host, Listing, Sink, Source, WriteMode};

pub use errors::{VERSION_CHANGED, codes};

/// One store's view of the storage. It holds no copy of the tree, only what has to be the same from
/// one call to the next.
#[derive(Debug, Default)]
pub struct S3 {
    /// The versions of the files being read: a file is read in several calls.
    versions: read::Versions,
    /// How long the versions are that rCommander reads by their name.
    sizes: versions::Sizes,
    /// Uploads whose abort failed, tried once more with the next call but a `read`.
    leftovers: Vec<multipart::Upload>,
}

/// The calls of the contract, as `guest.rs` answers them.
impl S3 {
    pub fn list(
        &mut self,
        host: &mut dyn Host,
        path: &str,
        cursor: Option<&str>,
    ) -> Result<Listing, Failure> {
        self.sweep(host);
        list::list(host, path, cursor)
    }

    pub fn stat(&mut self, host: &mut dyn Host, path: &str) -> Result<Entry, Failure> {
        self.sweep(host);
        object::stat(host, path)
    }

    pub fn read(
        &mut self,
        host: &mut dyn Host,
        path: &str,
        offset: u64,
        length: Option<u64>,
        out: Sink,
    ) -> Result<(), Failure> {
        read::read(&mut self.versions, host, path, (offset, length), out)
    }

    pub fn write(
        &mut self,
        host: &mut dyn Host,
        path: &str,
        mode: WriteMode,
        src: Source,
    ) -> Result<(), Failure> {
        self.sweep(host);
        write::write(self, host, path, write::Onto::Mode(mode), src)
    }

    pub fn rename(
        &mut self,
        host: &mut dyn Host,
        old_path: &str,
        new_path: &str,
        replace: bool,
    ) -> Result<(), Failure> {
        self.sweep(host);
        let onto = match replace {
            true => rename::Onto::Any,
            false => rename::Onto::Free,
        };
        rename::rename(&mut self.versions, host, old_path, new_path, onto)
    }

    pub fn mkdir(&mut self, host: &mut dyn Host, path: &str) -> Result<(), Failure> {
        self.sweep(host);
        write::mkdir(host, path)
    }

    pub fn remove_file(&mut self, host: &mut dyn Host, path: &str) -> Result<(), Failure> {
        self.sweep(host);
        object::remove_file(host, path)
    }

    pub fn remove_dir(&mut self, host: &mut dyn Host, path: &str) -> Result<(), Failure> {
        self.sweep(host);
        object::remove_dir(host, path)
    }

    pub fn stat_version(
        &mut self,
        host: &mut dyn Host,
        path: &str,
    ) -> Result<Option<String>, Failure> {
        self.sweep(host);
        versions::stat_version(host, path)
    }

    pub fn read_version(
        &mut self,
        host: &mut dyn Host,
        (path, version): (&str, &str),
        window: (u64, u64),
        out: Sink,
    ) -> Result<(), Failure> {
        versions::read_version(&mut self.sizes, host, (path, version), window, out)
    }

    pub fn write_version(
        &mut self,
        host: &mut dyn Host,
        (path, version): (&str, &str),
        src: Source,
    ) -> Result<(), Failure> {
        self.sweep(host);
        write::write(
            self,
            host,
            path,
            write::Onto::Version(versions::Version(version)),
            src,
        )
    }

    pub fn rename_version(
        &mut self,
        host: &mut dyn Host,
        old_path: &str,
        (new_path, version): (&str, &str),
    ) -> Result<(), Failure> {
        self.sweep(host);
        let onto = rename::Onto::Version(versions::Version(version));
        rename::rename(&mut self.versions, host, old_path, new_path, onto)
    }

    pub fn remove_version(
        &mut self,
        host: &mut dyn Host,
        (path, version): (&str, &str),
    ) -> Result<(), Failure> {
        self.sweep(host);
        versions::remove_version(host, path, version)
    }
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
