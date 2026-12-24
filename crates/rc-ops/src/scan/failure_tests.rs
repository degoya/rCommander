use std::io;

use super::*;

#[test]
fn windows_own_words_about_a_virus_are_findings_and_a_held_file_is_locked() {
    let found = |by| Some(ScanResult::Found { name: None, by });
    assert_eq!(of_windows(225), found(FoundBy::ReadBlocked));
    assert_eq!(of_windows(226), found(FoundBy::Removed));
    for code in [32, 33] {
        assert_eq!(of_windows(code), Some(Reason::Locked.into()));
    }
    for code in [0, 5, 224, 227] {
        assert_eq!(of_windows(code), None, "{code}");
    }
}

/// The numbers mean something else on other systems: 32 is a broken pipe there.
#[test]
fn an_error_number_counts_on_windows_alone() {
    let infected = VfsError::from_io(io::Error::from_raw_os_error(225), "/x");
    let expected = if cfg!(windows) {
        ScanResult::Found {
            name: None,
            by: FoundBy::ReadBlocked,
        }
    } else {
        Reason::Unreadable.into()
    };
    assert_eq!(result_of(&infected), expected);
}

#[test]
fn every_other_failure_is_not_checked_with_its_reason() {
    let path = || std::path::PathBuf::from("/x");
    for (error, reason) in [
        (VfsError::NotFound { path: path() }, Reason::Vanished),
        (
            VfsError::PermissionDenied { path: path() },
            Reason::Unreadable,
        ),
        (
            VfsError::PasswordRequired { path: path() },
            Reason::Encrypted,
        ),
        (
            VfsError::ArchiveLimit {
                path: path(),
                limit: "entries",
            },
            Reason::TooLarge,
        ),
        (
            VfsError::ArchiveDecoderMemory { path: path() },
            Reason::TooLarge,
        ),
        (
            VfsError::TimedOut {
                path: path(),
                seconds: 1,
            },
            Reason::Unreadable,
        ),
    ] {
        assert_eq!(result_of(&error), reason.into(), "{error}");
    }
}
