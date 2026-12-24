use std::{
    path::Path,
    time::{Duration, UNIX_EPOCH},
};

use rc_vfs::{BackendId, Entry, EntryKind, VfsPath};

use super::{FileMark, is_kept, unix_nanos};
use crate::JobKind;

fn entry(size: u64, secs: u64) -> Entry {
    Entry {
        size,
        modified: Some(UNIX_EPOCH + Duration::from_secs(secs)),
        ..Entry::new("big.iso".to_owned(), EntryKind::File)
    }
}

fn server(path: &str) -> VfsPath {
    VfsPath {
        backend: BackendId::sftp(7),
        path: path.into(),
    }
}

#[test]
fn a_mark_holds_while_size_and_time_hold() {
    let mark = FileMark::new(
        Path::new("/srv/big.iso"),
        &entry(100, 50),
        Path::new("/down/big.iso"),
        false,
    );
    assert!(mark.is_of(Path::new("/srv/big.iso"), Path::new("/down/big.iso")));
    assert!(!mark.is_of(Path::new("/srv/other.iso"), Path::new("/down/big.iso")));
    assert!(mark.unchanged(&entry(100, 50)));
    assert!(!mark.unchanged(&entry(101, 50)), "another size");
    assert!(!mark.unchanged(&entry(100, 51)), "another time");
}

#[test]
fn a_mark_reads_back_from_json() {
    let mark = FileMark::new(Path::new("/a"), &entry(3, 9), Path::new("/b"), true);
    let json = serde_json::to_string(&mark).expect("json");
    assert_eq!(serde_json::from_str::<FileMark>(&json).expect("read"), mark);
    assert_eq!(mark.modified_ns, Some(9_000_000_000));
    assert_eq!(unix_nanos(None), None);
}

#[test]
fn transfers_to_or_from_a_server_and_from_disk_to_disk_are_kept() {
    let upload = JobKind::Copy {
        sources: vec![VfsPath::local("/home/a")],
        target: server("/up"),
    };
    let download = JobKind::MoveAs {
        source: server("/srv/a"),
        target: VfsPath::local("/home/b"),
    };
    // RC-080-04: a copy on this machine's disks survives a killed process too.
    let local = JobKind::Copy {
        sources: vec![VfsPath::local("/a")],
        target: VfsPath::local("/b"),
    };
    let out_of_an_archive = JobKind::Copy {
        sources: vec![VfsPath::archive(
            VfsPath::local("/a.zip"),
            rc_vfs::ArchiveFormat::Zip,
            "/inner.txt",
        )],
        target: VfsPath::local("/b"),
    };
    // RC-130-72: its plugin may be gone by then, so such a job pauses for this run only.
    let onto_a_plugin_drive = JobKind::Copy {
        sources: vec![VfsPath::local("/a")],
        target: VfsPath {
            backend: BackendId::Plugin {
                plugin: "test-drive".to_owned(),
                connection_id: Some(1),
            },
            path: "/b".into(),
        },
    };
    let delete = JobKind::Delete {
        sources: vec![server("/srv/a")],
        mode: crate::DeleteMode::Permanent,
    };
    assert!(is_kept(&upload));
    assert!(is_kept(&download));
    assert!(is_kept(&local));
    assert!(!is_kept(&out_of_an_archive));
    assert!(!is_kept(&onto_a_plugin_drive));
    assert!(!is_kept(&delete));
}
