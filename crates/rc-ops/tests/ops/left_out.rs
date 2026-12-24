//! Names a folder's listing left out (RC-130-26): a copy says that they did not arrive, a delete
//! does not mention them.

use std::{path::Path, sync::Arc};

use async_trait::async_trait;
use rc_ops::{Backend, DeleteMode, JobKind, JobOptions, JobSpec, JobState};
use rc_vfs::{BackendId, Listed, MemoryFs, Vfs};

use crate::support::{Harness, exists, mem, read, write};

/// A backend that leaves two names out of the listing of `/data/sub`.
struct LeavesOut(MemoryFs);

#[async_trait]
impl rc_vfs::testing::Forward for LeavesOut {
    fn inner(&self) -> &dyn Vfs {
        &self.0
    }
    async fn list_counted(&self, dir: &Path) -> rc_vfs::Result<Listed> {
        Ok(Listed {
            entries: self.0.list(dir).await?,
            left_out: if dir == Path::new("/data/sub") { 2 } else { 0 },
        })
    }
}

#[tokio::test]
async fn a_copy_lists_the_folder_whose_names_were_left_out() {
    let harness = Harness::start();
    let source = MemoryFs::new();
    harness.queue.register(
        BackendId::Memory(1),
        Backend::new(Arc::new(LeavesOut(source.clone()))),
    );
    let target = harness.memory(2);
    write(&source, "/data/sub/a.txt", b"a").await;
    write(&target, "/dst/old.txt", b"o").await;
    let copied = harness
        .run(JobSpec {
            kind: JobKind::Copy {
                sources: vec![mem(1, "/data")],
                target: mem(2, "/dst"),
            },
            options: JobOptions::default(),
        })
        .await;
    assert_eq!(copied.state, JobState::Completed, "nothing was asked");
    let listed: Vec<_> = copied
        .failures
        .iter()
        .map(|failure| (failure.code.as_str(), failure.path.path.clone()))
        .collect();
    assert_eq!(listed, [("names_left_out", "/data/sub".into())]);
    assert_eq!(read(&target, "/dst/data/sub/a.txt").await, b"a");

    let deleted = harness
        .run(JobSpec {
            kind: JobKind::Delete {
                sources: vec![mem(1, "/data")],
                mode: DeleteMode::Permanent,
            },
            options: JobOptions::default(),
        })
        .await;
    assert!(deleted.failures.is_empty(), "{:?}", deleted.failures);
    assert!(!exists(&source, "/data").await);
}
