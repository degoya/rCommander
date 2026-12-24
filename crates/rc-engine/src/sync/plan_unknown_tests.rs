//! What a comparison does not know - names a listing left out, folders and files it could not read -
//! never leads to a delete, and the plan says so (RC-130-26).

use std::{
    io,
    path::{Path, PathBuf},
};

use async_trait::async_trait;
use rc_vfs::{Entry, Listed, LocalFs, ReadStream, Vfs, VfsError, VfsPath};
use tokio_util::sync::CancellationToken;

use super::{
    plan,
    tests::{file, lines, trees},
};
use crate::{
    EngineError,
    compare::Side,
    sync::{SyncAction, SyncMode, SyncOperation, SyncOptions, SyncPlan},
};

/// The local disk, whose folder `folder` holds one name more than its listing tells the entry of.
struct LeavesOut {
    inner: LocalFs,
    folder: PathBuf,
}

#[async_trait]
impl rc_vfs::testing::Forward for LeavesOut {
    fn inner(&self) -> &dyn Vfs {
        &self.inner
    }
    async fn list_counted(&self, dir: &Path) -> rc_vfs::Result<Listed> {
        Ok(Listed {
            entries: self.inner.list(dir).await?,
            left_out: u64::from(dir == self.folder),
        })
    }
}

/// RC-130-26: where one side's listing left a name out, an entry only the other side seems to have
/// may be that one. A mirror deletes neither it nor anything below it, in no mode and not by hand,
/// says how many there are, and deletes elsewhere as before.
#[tokio::test]
async fn nothing_is_deleted_where_the_other_side_left_a_name_out() {
    let (left, right) = trees();
    file(left.path(), "sub/same.txt", "s", 0);
    file(right.path(), "sub/same.txt", "s", 0);
    file(right.path(), "sub/lone.txt", "l", 0);
    file(right.path(), "sub/dir/inner.txt", "i", 0);
    file(right.path(), "extra.txt", "e", 0);
    let hiding = LeavesOut {
        inner: LocalFs::new(),
        folder: left.path().join("sub"),
    };
    let local = LocalFs::new();
    let (left, right) = (VfsPath::local(left.path()), VfsPath::local(right.path()));
    let (hiding, real) = (
        Side {
            vfs: &hiding,
            path: &left,
        },
        Side {
            vfs: &local,
            path: &right,
        },
    );
    for mirror_right in [true, false] {
        let (l, r, mode, delete) = if mirror_right {
            (
                hiding,
                real,
                SyncMode::MirrorToRight,
                SyncAction::DeleteRight,
            )
        } else {
            (real, hiding, SyncMode::MirrorToLeft, SyncAction::DeleteLeft)
        };
        let options = SyncOptions {
            mode,
            ..SyncOptions::default()
        };
        let mut plan = plan(l, r, &options, &CancellationToken::new())
            .await
            .expect("plans");
        let deleting: Vec<String> = plan
            .rows
            .iter()
            .filter(|row| row.action == delete)
            .map(|row| row.path.display().to_string())
            .collect();
        assert_eq!(deleting, ["extra.txt"], "{mode:?}");
        assert_eq!(plan.skipped, 1);
        assert_eq!(plan.summary().unsure, 3, "lone.txt, dir and inner.txt");
        let sub = plan.rows.iter().find(|row| row.path == Path::new("sub"));
        assert!(sub.is_some_and(|row| row.partial));
        let lone = plan
            .rows
            .iter()
            .position(|row| row.path == Path::new("sub").join("lone.txt"))
            .expect("a row");
        assert_eq!(plan.rows[lone].proposed(mode), SyncAction::None);
        let refused = plan.set_action(lone, delete).expect_err("not by hand");
        assert_eq!(refused.code(), "sync_action_invalid");
    }
}

/// The local disk, on which the folders and files `at` cannot be read.
struct Unreadable {
    inner: LocalFs,
    at: Vec<PathBuf>,
    how: fn(&Path) -> VfsError,
}

#[async_trait]
impl rc_vfs::testing::Forward for Unreadable {
    fn inner(&self) -> &dyn Vfs {
        &self.inner
    }
    async fn list(&self, dir: &Path) -> rc_vfs::Result<Vec<Entry>> {
        if self.at.iter().any(|at| at == dir) {
            return Err((self.how)(dir));
        }
        self.inner.list(dir).await
    }
    async fn open_read(&self, path: &Path) -> rc_vfs::Result<ReadStream> {
        if self.at.iter().any(|at| at == path) {
            return Err((self.how)(path));
        }
        self.inner.open_read(path).await
    }
}

fn denied(path: &Path) -> VfsError {
    VfsError::PermissionDenied {
        path: path.to_path_buf(),
    }
}

fn lost(path: &Path) -> VfsError {
    VfsError::from_io(io::ErrorKind::ConnectionReset.into(), path)
}

/// Compares `left` with `right`, on which `at` cannot be read.
async fn against(
    left: &Path,
    right: &Path,
    at: &[&str],
    how: fn(&Path) -> VfsError,
    options: &SyncOptions,
) -> Result<SyncPlan, EngineError> {
    let vfs = Unreadable {
        inner: LocalFs::new(),
        at: at.iter().map(|at| right.join(at)).collect(),
        how,
    };
    let (left, right) = (VfsPath::local(left), VfsPath::local(right));
    plan(
        Side {
            vfs: &LocalFs::new(),
            path: &left,
        },
        Side {
            vfs: &vfs,
            path: &right,
        },
        options,
        &CancellationToken::new(),
    )
    .await
}

fn mirror() -> SyncOptions {
    SyncOptions {
        mode: SyncMode::MirrorToRight,
        ..SyncOptions::default()
    }
}

/// RC-130-26: a folder that cannot be listed keeps both its sides as they are, and so do the
/// folders it lies in as a whole; the rest is compared and proposed as before.
#[tokio::test]
async fn an_unreadable_folder_is_left_alone_and_the_rest_compared() {
    let (left, right) = trees();
    file(left.path(), "both/shut/new.txt", "n", 0);
    file(right.path(), "both/shut/old.txt", "o", 0);
    file(right.path(), "extra/deep/shut/x.txt", "x", 0);
    file(right.path(), "extra/y.txt", "y", 0);
    file(right.path(), "gone.txt", "g", 0);
    let shut = ["both/shut", "extra/deep/shut"];
    let mut plan = against(left.path(), right.path(), &shut, denied, &mirror())
        .await
        .expect("the rest is compared");
    assert_eq!(
        lines(&plan),
        [
            "gone.txt RightOnly DeleteRight",
            "both Equal None",
            "both/shut NotCompared None",
            "extra RightOnly DeleteRight",
            "extra/y.txt RightOnly DeleteRight",
            "extra/deep RightOnly DeleteRight",
            "extra/deep/shut NotCompared None",
        ]
    );
    assert!(plan.rows[1..4].iter().all(|row| row.partial));
    assert!(plan.rows[2].left.is_some() && plan.rows[2].right.is_some());
    assert_eq!(plan.summary().not_compared, 2);
    assert!(plan.set_action(6, SyncAction::DeleteRight).is_err());
    let operations = plan.operations(true).expect("confirmed");
    let root = VfsPath::local(right.path());
    let files = ["gone.txt", "extra/y.txt"].map(|file| root.join(file));
    assert_eq!(
        operations,
        [SyncOperation::Delete {
            sources: files.to_vec()
        }],
        "no folder as a whole"
    );
}

/// RC-130-26: two files whose contents cannot be read are not equal, not different, and stay.
#[tokio::test]
async fn files_that_cannot_be_read_are_not_compared() {
    let (left, right) = trees();
    for root in [left.path(), right.path()] {
        file(root, "locked.txt", "same", 0);
        file(root, "open.txt", "same", 0);
    }
    let options = SyncOptions {
        by_content: true,
        ..mirror()
    };
    let plan = against(left.path(), right.path(), &["locked.txt"], denied, &options)
        .await
        .expect("the rest is compared");
    assert_eq!(
        lines(&plan),
        ["locked.txt NotCompared None", "open.txt Equal None"]
    );
}

/// A root that cannot be read, or a server that no longer answers, still ends the comparison.
#[tokio::test]
async fn an_unreadable_root_and_a_lost_server_end_the_comparison() {
    let (left, right) = trees();
    file(left.path(), "sub/a.txt", "a", 0);
    file(right.path(), "sub/a.txt", "a", 0);
    let root = against(left.path(), right.path(), &[""], denied, &mirror()).await;
    assert_eq!(root.expect_err("no root").code(), "permission_denied");
    let gone = against(left.path(), right.path(), &["sub"], lost, &mirror()).await;
    assert!(gone.is_err(), "the server is gone");
}
