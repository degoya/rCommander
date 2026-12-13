//! What a packer's answers become for the archive backend.

use std::{path::Path, time::SystemTime};

use rc_plugin_api::packer::{ArchiveEntry, Entry, EntryKind};
use rc_plugin_host::codes;
use rc_plugin_types::{Failure, FailureKind};
use rc_vfs::{PluginEntryKind, VfsError};

use super::{listed, vfs_error};

fn error(kind: FailureKind, code: Option<&str>, with_password: bool) -> VfsError {
    let failure = match code {
        Some(code) => Failure::coded(kind, code),
        None => Failure::new(kind),
    };
    vfs_error(&failure, Path::new("data.cpio"), with_password)
}

#[test]
fn a_refusal_over_the_password_asks_for_one_or_calls_it_wrong() {
    assert!(matches!(
        error(FailureKind::WrongPassword, None, false),
        VfsError::PasswordRequired { .. }
    ));
    assert!(matches!(
        error(FailureKind::WrongPassword, Some("cpio.password"), true),
        VfsError::PasswordWrong { .. }
    ));
}

#[test]
fn the_hosts_limits_are_archive_limits() {
    for code in [
        codes::PLUGIN_ARCHIVE_TOO_LARGE,
        codes::PLUGIN_OUTPUT_TOO_LARGE,
    ] {
        assert!(matches!(
            error(FailureKind::Io, Some(code), false),
            VfsError::ArchiveLimit { .. }
        ));
    }
}

#[test]
fn a_cancelled_call_is_cancelled() {
    assert!(matches!(
        error(FailureKind::Cancelled, None, false),
        VfsError::Cancelled { .. }
    ));
    assert!(matches!(
        error(FailureKind::Other, Some(codes::PLUGIN_CANCELLED), false),
        VfsError::Cancelled { .. }
    ));
}

#[test]
fn a_plugins_own_words_never_reach_the_error() {
    let damaged = error(FailureKind::BadData, Some("cpio.<script>"), false);
    let VfsError::ArchiveDamaged { reason, .. } = &damaged else {
        panic!("{damaged}");
    };
    assert_eq!(reason, "plugin_failed");
    let crashed = error(FailureKind::Other, Some(codes::PLUGIN_CRASHED), false);
    assert!(matches!(crashed, VfsError::Io { .. }));
    assert!(crashed.to_string().contains("plugin_crashed"));
}

#[test]
fn a_listed_entry_keeps_what_the_plugin_said_for_the_backend_to_judge() {
    let entry = listed(ArchiveEntry {
        folder: "../docs".to_owned(),
        entry: Entry {
            name: "a.txt".to_owned(),
            kind: EntryKind::File,
            size: Some(5),
            modified: Some("2025-11-19T10:00:00+00:00".to_owned()),
            attributes: 0x3,
        },
        packed: Some(2),
        encrypted: true,
    });
    // The name is not cleaned here: `rc_vfs::archive` does that for every format.
    assert_eq!(entry.folder, "../docs");
    assert_eq!(entry.kind, PluginEntryKind::File);
    assert_eq!((entry.size, entry.packed), (Some(5), Some(2)));
    assert!(entry.readonly && entry.hidden && entry.encrypted);
    let seconds = entry
        .modified
        .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|since| since.as_secs());
    assert_eq!(seconds, Some(1_763_546_400));
}

#[test]
fn a_time_that_is_none_is_no_time() {
    let entry = listed(ArchiveEntry {
        folder: String::new(),
        entry: Entry {
            name: "docs".to_owned(),
            kind: EntryKind::Folder,
            size: None,
            modified: Some("yesterday".to_owned()),
            attributes: 0,
        },
        packed: None,
        encrypted: false,
    });
    assert_eq!(entry.kind, PluginEntryKind::Dir);
    assert_eq!(entry.modified, None);
}
