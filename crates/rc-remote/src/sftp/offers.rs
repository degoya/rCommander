//! What a server offers beyond version 3 of the protocol, of what this backend has a use for: the
//! names of its answer to the version exchange, each with the version of the extension.

use russh_sftp::protocol::Version;

use super::{change::POSIX_RENAME, server_copy::COPY_DATA};

/// The numbers of a file system, OpenSSH's version of `statvfs`.
const STATVFS: &str = "statvfs@openssh.com";

/// The extensions one server offers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Offers {
    /// A rename that replaces (`change.rs`).
    pub posix_rename: bool,
    /// A copy the server makes itself (`server_copy.rs`, RC-130-87).
    pub copy_data: bool,
    /// Which file system a path lies on: a rename onto another one says only that it failed.
    pub statvfs: bool,
}

impl Offers {
    pub(super) fn of(version: &Version) -> Self {
        let offers = |name: &str, number: &str| {
            version
                .extensions
                .get(name)
                .is_some_and(|offered| offered == number)
        };
        Self {
            posix_rename: offers(POSIX_RENAME, "1"),
            copy_data: offers(COPY_DATA, "1"),
            statvfs: offers(STATVFS, "2"),
        }
    }
}
