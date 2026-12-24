use std::path::PathBuf;

use rc_vfs::{ArchiveFormat, BackendId, VfsPath};

use super::{Arrival, Arrived, common_folder};
use crate::{DeleteMode, ExtractSettings, JobKind};

const SERVER: BackendId = BackendId::Ftp { connection_id: 1 };

fn on(backend: BackendId, path: &str) -> VfsPath {
    VfsPath {
        backend,
        path: path.into(),
    }
}

fn copy(source: VfsPath, target: VfsPath) -> JobKind {
    JobKind::Copy {
        sources: vec![source],
        target,
    }
}

fn extract(archive: VfsPath, target: VfsPath) -> JobKind {
    JobKind::Extract {
        archives: vec![archive],
        target,
        settings: ExtractSettings::default(),
    }
}

/// Only what comes to this computer from a server or out of an archive counts.
#[test]
fn what_brings_files_to_this_computer() {
    let here = || VfsPath::local("/here");
    let there = || on(SERVER, "/there/a.zip");
    let how = |unpacked, downloaded| {
        Some(Arrival {
            unpacked,
            downloaded,
        })
    };
    let inside = |outer| VfsPath::archive(outer, ArchiveFormat::Zip, "/x.txt");
    for (kind, expected) in [
        (copy(there(), here()), how(false, true)),
        (copy(here(), here()), None),
        (copy(here(), there()), None),
        (copy(there(), there()), None),
        (copy(inside(here()), here()), how(true, false)),
        (copy(inside(there()), here()), how(true, true)),
        (extract(here(), here()), how(true, false)),
        (extract(there(), here()), how(true, true)),
        (extract(here(), there()), None),
        (
            JobKind::MoveAs {
                source: there(),
                target: here(),
            },
            how(false, true),
        ),
        (
            JobKind::Delete {
                sources: vec![there()],
                mode: DeleteMode::Permanent,
            },
            None,
        ),
    ] {
        assert_eq!(Arrival::of(&kind), expected, "{kind:?}");
    }
}

#[test]
fn the_files_share_a_folder() {
    let folder = |files: &[&str]| {
        let mut files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
        files.sort();
        common_folder(&files)
    };
    assert_eq!(folder(&["/a/b/c.txt"]), PathBuf::from("/a/b"));
    assert_eq!(folder(&["/a/b/c.txt", "/a/bc/d.txt"]), PathBuf::from("/a"));
    assert_eq!(folder(&["/a/b/c.txt", "/a/z.txt"]), PathBuf::from("/a"));
    assert_eq!(folder(&["/a/x", "/a/x/y"]), PathBuf::from("/a"));
}

/// The check names each file once and shows its number; its serde form keeps the names out.
#[test]
fn a_check_is_about_each_file_once() {
    let arrived = |files: &[&str], guarded| {
        let mut arrived = Arrived::new(Arrival::default(), guarded);
        arrived.files = files.iter().map(PathBuf::from).collect();
        arrived
    };
    let mut all = arrived(&["/a/2", "/a/1"], false);
    all.join(arrived(&["/a/1"], true));
    assert!(all.guarded, "one guarded job guards the check");
    let kind = all.into_check();
    let json = serde_json::to_string(&kind).expect("json");
    assert!(!json.contains("/a/1"), "{json}");
    let JobKind::Scan {
        sources,
        written: Some(written),
        ..
    } = kind
    else {
        panic!("a check of new files");
    };
    assert_eq!(sources, [VfsPath::local("/a")]);
    assert_eq!(written.count, 2);
    assert_eq!(
        written.sources(),
        [VfsPath::local("/a/1"), VfsPath::local("/a/2")]
    );
}
