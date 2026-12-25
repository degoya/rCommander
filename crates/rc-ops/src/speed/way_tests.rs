//! What the speed limit counts, by the ends of a job (RC-130-83).

use rc_vfs::{ArchiveFormat, VfsPath};

use super::*;

const SERVER: BackendId = BackendId::sftp(1);

fn tree(connection_id: Option<i64>) -> BackendId {
    BackendId::Plugin {
        plugin: "store".into(),
        connection_id,
    }
}

fn at(backend: &BackendId) -> VfsPath {
    VfsPath {
        backend: backend.clone(),
        path: "/x".into(),
    }
}

fn inside(backend: &BackendId) -> BackendId {
    BackendId::Archive {
        outer: Box::new(at(backend)),
        format: ArchiveFormat::Zip,
    }
}

/// Whether a job counts its source, whether it reads its target back under the limit, and whether
/// it counts what it writes there.
fn counted(kind: &JobKind, source: &BackendId) -> (bool, bool, bool) {
    let way = Way::of(kind, source, Arc::default(), Control::default());
    (way.source, way.target, way.written)
}

fn copied(source: &BackendId, target: &BackendId) -> (bool, bool, bool) {
    let kind = JobKind::Copy {
        sources: vec![at(source)],
        target: at(target),
    };
    counted(&kind, source)
}

#[test]
fn a_copy_counts_its_server_side_and_a_copy_between_servers_once() {
    let local = BackendId::Local;
    assert_eq!(copied(&local, &local), (false, false, false));
    let ftp = BackendId::Ftp { connection_id: 2 };
    for server in [SERVER, ftp, tree(Some(3))] {
        assert_eq!(copied(&server, &local), (true, false, false), "{server:?}");
        assert_eq!(copied(&local, &server), (false, true, true), "{server:?}");
        assert_eq!(copied(&server, &SERVER), (true, true, false), "{server:?}");
        assert_eq!(copied(&inside(&server), &local), (true, false, false));
    }
}

#[test]
fn a_tree_without_a_connection_and_an_archive_on_a_disk_are_not_far() {
    let local = BackendId::Local;
    for near in [tree(None), inside(&local), BackendId::Memory(1)] {
        assert_eq!(copied(&near, &local), (false, false, false), "{near:?}");
        assert_eq!(copied(&local, &near), (false, false, false), "{near:?}");
    }
}

#[test]
fn unpacking_onto_a_server_counts_the_files_and_not_the_archive() {
    let unpack = |archive: &BackendId, target: &BackendId| {
        let kind = JobKind::Extract {
            archives: vec![at(archive)],
            target: at(target),
            settings: crate::ExtractSettings::default(),
        };
        counted(&kind, archive)
    };
    assert_eq!(unpack(&SERVER, &BackendId::Local), (true, false, false));
    assert_eq!(unpack(&BackendId::Local, &SERVER), (false, true, true));
    assert_eq!(unpack(&SERVER, &SERVER), (false, true, true));
}

#[test]
fn a_job_with_one_end_counts_what_it_reads_there() {
    let kind = JobKind::TestArchive {
        archive: at(&SERVER),
    };
    assert_eq!(counted(&kind, &SERVER), (true, true, false));
    assert_eq!(counted(&kind, &BackendId::Local), (false, false, false));
}

#[test]
fn a_buffer_goes_out_in_pieces_only_where_it_counts_and_a_limit_is_set() {
    let speed = Arc::new(SpeedLimit::default());
    let way = |source: &BackendId, target: &BackendId| {
        let kind = JobKind::Copy {
            sources: vec![at(source)],
            target: at(target),
        };
        Way::of(&kind, source, Arc::clone(&speed), Control::default())
    };
    let up = way(&BackendId::Local, &SERVER);
    let down = way(&SERVER, &BackendId::Local);
    assert_eq!(up.piece(), usize::MAX);
    speed.set(32 * 1024);
    assert_eq!(up.piece(), 2048);
    assert_eq!(down.piece(), usize::MAX);
}
