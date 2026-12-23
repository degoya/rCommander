use std::{path::Path, sync::Arc};

use rc_vfs::{MemoryFs, PluginSource as _, PluginSources as _, PluginTarget as _, WriteMode};
use tokio::sync::watch;

use super::{Shared, Source, Sources, Target};
use crate::{
    control::Control,
    pack::write::{Member, MemberKind},
};

fn shared() -> (Arc<Shared>, Control, watch::Receiver<u64>) {
    let control = Control::default();
    let (bytes, seen) = watch::channel(0);
    (
        Shared::new(control.clone(), bytes, Default::default()),
        control,
        seen,
    )
}

async fn file(bytes: &[u8]) -> MemoryFs {
    let fs = MemoryFs::new();
    rc_vfs::conformance::write_file(&fs, Path::new("/f"), WriteMode::Truncate, bytes).await;
    fs
}

/// The file `/f` of `fs` as it was counted with `size` bytes.
fn sources(fs: &MemoryFs, size: u64, shared: &Arc<Shared>) -> Sources {
    Sources {
        vfs: Arc::new(fs.clone()),
        members: Arc::new(vec![Member {
            path: "/f".into(),
            name: "f".to_owned(),
            kind: MemberKind::File,
            size,
            modified: None,
            mode: None,
            readonly: false,
        }]),
        guard: None,
        shared: Arc::clone(shared),
    }
}

#[tokio::test]
async fn a_source_reads_at_any_offset_and_ends_at_its_size() {
    let fs = file(b"0123456789").await;
    let (shared, _control, _seen) = shared();
    let source = Source::archive(Arc::new(fs), Path::new("/f"), 10, Arc::clone(&shared));
    assert_eq!(source.name(), "f");
    assert_eq!(source.read_at(0, 4).await.expect("read"), b"0123");
    assert_eq!(source.read_at(4, 2).await.expect("read"), b"45");
    assert_eq!(source.read_at(1, 3).await.expect("read"), b"123");
    assert_eq!(source.read_at(8, 100).await.expect("read"), b"89");
    assert!(source.read_at(10, 5).await.expect("read").is_empty());
    assert!(source.read_at(u64::MAX, 5).await.expect("read").is_empty());
    assert!(shared.trouble().is_none());
}

#[tokio::test]
async fn a_file_that_grew_is_told_and_one_that_shrank_fails() {
    let fs = file(b"0123456789").await;
    let (shared, _control, seen) = shared();
    let source = sources(&fs, 8, &shared).open(0).await.expect("open");
    assert_eq!(source.read_at(0, 100).await.expect("read"), b"01234567");
    assert_eq!(shared.grown.take(), [Path::new("/f")]);
    assert_eq!(*seen.borrow(), 8);
    let source = sources(&fs, 12, &shared).open(0).await.expect("open");
    assert!(source.read_at(0, 12).await.is_err());
    assert!(shared.trouble().is_some(), "the job keeps the reason");
}

#[tokio::test]
async fn a_cancelled_job_reads_and_writes_no_more() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("t");
    let fs = file(b"0123").await;
    let (shared, control, _seen) = shared();
    let mut target = Target::create(&path, true, Arc::clone(&shared))
        .await
        .expect("create");
    target.write_at(2, b"cd").await.expect("write");
    target.write_at(0, b"ab").await.expect("write");
    target.sync().await.expect("sync");
    assert_eq!(std::fs::read(&path).expect("read"), b"abcd");
    let mut sources = sources(&fs, 4, &shared);
    let source = sources.open(0).await.expect("open");
    control.cancel();
    assert!(source.read_at(0, 4).await.is_err());
    assert!(sources.open(0).await.is_err());
    assert!(target.write_at(4, b"e").await.is_err());
    assert!(shared.trouble().is_none(), "a cancel is no failure");
}

#[tokio::test]
async fn the_target_is_created_new() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("t");
    std::fs::write(&path, b"there").expect("write");
    let (shared, _control, _seen) = shared();
    assert!(Target::create(&path, true, shared).await.is_err());
    assert_eq!(std::fs::read(&path).expect("read"), b"there");
}
