//! RC-130-91: which counted folders a job takes the number from.

use std::sync::Arc;

use rc_ops::{DeleteMode, JobOptions, JobState};
use rc_vfs::ArchiveFormat;

use super::*;
use crate::{Command, PanelState, TransferRequest, test_support};

fn local(path: &str) -> VfsPath {
    VfsPath::local(path)
}

fn in_archive(file: &str, path: &str) -> VfsPath {
    VfsPath {
        backend: BackendId::Archive {
            outer: Box::new(local(file)),
            format: ArchiveFormat::Zip,
        },
        path: path.into(),
    }
}

/// The names among `x`, `Y` and `z`, counted in `dir`, that `paths` touch.
fn hit(dir: &VfsPath, paths: &[VfsPath]) -> Vec<String> {
    let sizes: BTreeMap<String, DirSize> = ["x", "Y", "z"]
        .map(|name| (name.to_owned(), DirSize::Bytes(1)))
        .into();
    let mut names = touched(dir, &sizes, paths);
    names.sort();
    names
}

#[test]
fn a_change_at_any_depth_touches_the_folder_that_holds_it() {
    let dir = local("/d");
    assert_eq!(hit(&dir, &[local("/d/x/deep/er/f")]), ["x"]);
    assert_eq!(hit(&dir, &[local("/d/x")]), ["x"]);
    assert_eq!(hit(&dir, &[local("/D/y/f")]), ["Y"], "in any case");
    assert_eq!(hit(&dir, &[local("/d/z/f"), local("/d/x/f")]), ["x", "z"]);
    assert!(hit(&dir, &[local("/d/new.txt")]).is_empty(), "beside them");
    assert!(hit(&dir, &[local("/d/xx/f"), local("/other/x/f")]).is_empty());
    assert!(hit(&dir, &[in_archive("/e.zip", "/d/x")]).is_empty());
}

#[test]
fn a_change_to_the_folder_shown_or_above_it_touches_every_folder() {
    let dir = local("/a/d");
    for path in ["/a/d", "/a"] {
        assert_eq!(hit(&dir, &[local(path)]), ["Y", "x", "z"], "{path}");
    }
}

#[test]
fn an_archive_counts_as_the_place_of_its_file() {
    let into = in_archive("/d/x/a.zip", "/docs/f");
    assert_eq!(hit(&local("/d"), std::slice::from_ref(&into)), ["x"]);
    let inside = in_archive("/d/x/a.zip", "/");
    assert_eq!(hit(&inside, &[local("/d/x/a.zip")]), ["Y", "x", "z"]);
    assert_eq!(hit(&inside, &[in_archive("/d/x/a.zip", "/z/f")]), ["z"]);
}

#[test]
fn a_servers_files_as_root_are_the_logins() {
    let at = |root, path: &str| VfsPath {
        backend: BackendId::Sftp {
            connection_id: 4,
            root,
        },
        path: path.into(),
    };
    assert_eq!(hit(&at(false, "/d"), &[at(true, "/d/x/f")]), ["x"]);
}

#[test]
fn a_job_names_what_it_writes_and_what_it_takes_away() {
    let (sources, target) = (vec![local("/s/one")], local("/t"));
    let copy = JobKind::Copy {
        sources: sources.clone(),
        target: target.clone(),
    };
    assert_eq!(written(&copy), [local("/t/one")], "not what it reads");
    let moved = JobKind::Move {
        sources: sources.clone(),
        target,
    };
    assert_eq!(written(&moved), [local("/t/one"), local("/s/one")]);
    let delete = JobKind::Delete {
        sources: sources.clone(),
        mode: DeleteMode::Permanent,
    };
    assert_eq!(written(&delete), sources);
    let scan = JobKind::Scan {
        sources,
        archives: false,
        written: None,
    };
    assert!(written(&scan).is_empty());
    // Parts beside the folders of `/d` touch none of them; in `/d/x` they touch `x`.
    let split = |target| JobKind::Split {
        source: local("/s/one"),
        target: local(target),
        part_size: 1,
    };
    let dir = local("/d");
    assert!(hit(&dir, &written(&split("/d"))).is_empty());
    assert_eq!(hit(&dir, &written(&split("/d/x"))), ["x"]);
}

/// A copy into `x/deep` leaves the time of `x` as it was, and still takes its number; the panel
/// need not be read again for it.
#[tokio::test]
async fn a_copy_deep_into_a_counted_folder_takes_its_number() {
    let (_root, engine) =
        test_support::engine(&[("x/deep/f", "12"), ("y/f", "123"), ("new.txt", "1234")]).await;
    engine
        .dispatch(Command::CountDirContent { panel: None })
        .await
        .expect("count");
    let counted = |state: &PanelState| {
        let sizes = Arc::clone(&state.dir_sizes);
        ["x", "y"].map(|name| sizes.get(name).copied())
    };
    let both = [Some(DirSize::Bytes(2)), Some(DirSize::Bytes(3))];
    until(&engine, |state| counted(state) == both).await;

    let copy = Command::OpsCopy(TransferRequest {
        panel: None,
        sources: vec!["new.txt".into()],
        target: Some("x/deep".into()),
        options: JobOptions::default(),
        rename_mask: None,
    });
    let job = test_support::expect_job(engine.dispatch(copy).await.expect("queued"));
    let done = engine.ops().wait(job.id).await.expect("known");
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    until(&engine, |state| {
        counted(state) == [None, Some(DirSize::Bytes(3))]
    })
    .await;
}

async fn until(engine: &Engine, holds: impl Fn(&PanelState) -> bool) {
    for _ in 0..500 {
        if holds(&engine.panel(PanelId::Left)) {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("got {:?}", engine.panel(PanelId::Left).dir_sizes);
}
