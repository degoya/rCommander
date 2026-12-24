//! What a failure to look at or read a file says about it.

use rc_scan::Reason;
use rc_vfs::VfsError;

use super::report::{FoundBy, ScanResult};

/// `ERROR_SHARING_VIOLATION` and `ERROR_LOCK_VIOLATION`.
const HELD: [i32; 2] = [32, 33];
/// `ERROR_VIRUS_INFECTED`: the virus protection refused the reading.
const VIRUS_INFECTED: i32 = 225;
/// `ERROR_VIRUS_DELETED`: it removed the file.
const VIRUS_DELETED: i32 = 226;

/// The result of a file that failed with `error`: never "no finding".
pub(super) fn result_of(error: &VfsError) -> ScanResult {
    let windows = match error {
        VfsError::Io { source, .. } if cfg!(windows) => source.raw_os_error(),
        _ => None,
    };
    if let Some(known) = windows.and_then(of_windows) {
        return known;
    }
    match error {
        VfsError::NotFound { .. } => Reason::Vanished,
        VfsError::PasswordRequired { .. }
        | VfsError::PasswordWrong { .. }
        | VfsError::RarEncrypted { .. } => Reason::Encrypted,
        // Past a limit for archives: it is not unpacked any further.
        VfsError::ArchiveLimit { .. } | VfsError::ArchiveDecoderMemory { .. } => Reason::TooLarge,
        _ => Reason::Unreadable,
    }
    .into()
}

/// What Windows' error `code` says about a file, where it says something.
fn of_windows(code: i32) -> Option<ScanResult> {
    let by = match code {
        VIRUS_INFECTED => FoundBy::ReadBlocked,
        VIRUS_DELETED => FoundBy::Removed,
        code if HELD.contains(&code) => return Some(Reason::Locked.into()),
        _ => return None,
    };
    Some(ScanResult::Found { name: None, by })
}

#[cfg(test)]
#[path = "failure_tests.rs"]
mod tests;
