//! `multi_rename_apply`'s answer after a run that failed in the middle of a swap (RC-080-64):
//! the job as it ended, its automatic undo and the entries it left under temporary names,
//! without a look at ops_list.

use std::{fs, path::Path, sync::Arc};

use async_trait::async_trait;
use rc_engine::BackendId;
use rc_ops::Backend;
use rc_vfs::{LocalFs, Vfs, VfsError};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::test_support::{Fixture, call, connect};

/// The temporary names of a swap (`rc_rename::TEMP_PREFIX`).
const TEMP_PREFIX: &str = ".rc-rename-";

/// The local disk refusing the swap's middle step - the rename between two plain names, as an
/// open file refuses it on Windows - and with `back_too` every rename off a temporary name.
struct Refusing {
    inner: LocalFs,
    back_too: bool,
}

fn temporary(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with(TEMP_PREFIX))
}

#[async_trait]
impl rc_vfs::testing::Forward for Refusing {
    fn inner(&self) -> &dyn Vfs {
        &self.inner
    }
    async fn rename(&self, from: &Path, to: &Path) -> rc_vfs::Result<()> {
        let plain = !temporary(from) && !temporary(to);
        if plain || (self.back_too && temporary(from)) {
            return Err(VfsError::PermissionDenied {
                path: from.to_path_buf(),
            });
        }
        self.inner.rename(from, to).await
    }
}

/// `a.txt` and `b.txt` holding their names, the jobs on the refusing disk; the answer of their
/// swap through `multi_rename_apply`.
async fn failed_swap(back_too: bool) -> (TempDir, Value) {
    let fixture = Fixture::new();
    for name in ["a.txt", "b.txt"] {
        fs::write(fixture.root().join(name), name).expect("write");
    }
    let built = fixture.build().await;
    let refusing = Refusing {
        inner: LocalFs::new(),
        back_too,
    };
    let engine = built.context.engine();
    engine
        .ops()
        .register(BackendId::Local, Backend::new(Arc::new(refusing)));
    let client = connect(&built.context).await;
    let swap = json!({
        "names": ["a.txt", "b.txt"],
        "search": { "find": "a|b", "replace": "b|a", "case_sensitive": true }
    });
    let answer = call(&client, "multi_rename_apply", swap).await;
    (built.root, answer)
}

/// The automatic undo (on by default) reversed the swap: the answer says so.
#[tokio::test]
async fn the_answer_says_the_failed_run_was_rolled_back() {
    let (root, answer) = failed_swap(false).await;
    assert_eq!(answer["kind"], "rename_run", "{answer}");
    let job = &answer["job"];
    assert_eq!(job["state"], "failed", "{answer}");
    assert_eq!(job["kind"]["rollback"], true, "{answer}");
    assert_eq!(job["report"]["kind"], "rename_stopped", "{answer}");
    assert_eq!(job["report"]["rolled_back"], true, "{answer}");
    assert_eq!(job["report"]["parked"], json!([]), "{answer}");
    assert_eq!(job["failures"][0]["code"], "permission_denied", "{answer}");
    let a = fs::read_to_string(root.path().join("a.txt")).expect("a");
    assert_eq!(a, "a.txt", "as before the run");
}

/// The undo failed too: the answer names the parked entry with its temporary, old and new name.
#[tokio::test]
async fn the_answer_names_each_parked_entry() {
    let (root, answer) = failed_swap(true).await;
    let report = &answer["job"]["report"];
    assert_eq!(report["kind"], "rename_stopped", "{answer}");
    assert_eq!(report["rolled_back"], false, "{answer}");
    let parked = report["parked"]
        .as_array()
        .unwrap_or_else(|| panic!("parked entries: {answer}"));
    assert_eq!(parked.len(), 1, "{answer}");
    let temp = parked[0]["temp"].as_str().expect("a temporary name");
    let old = parked[0]["old"].as_str().expect("an old name");
    assert!(temp.starts_with(TEMP_PREFIX), "{answer}");
    assert_ne!(parked[0]["old"], parked[0]["new"], "{answer}");
    let held = fs::read_to_string(root.path().join(temp)).expect("parked");
    assert_eq!(held, old, "the parked entry holds its old name's file");
}

/// An undo leads every name an entry had on its way back to its first one (RC-120-89).
#[test]
fn an_undo_leads_back_to_the_first_names() {
    let swap = [("a", "t"), ("b", "a"), ("t", "b")];
    assert_eq!(super::reversed(&swap), [("t", "a"), ("a", "b"), ("b", "a")]);
    assert_eq!(super::reversed(&[("x", "y")]), [("y", "x")]);
}
