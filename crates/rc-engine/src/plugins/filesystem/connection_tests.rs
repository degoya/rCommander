//! The trees of a connection plugin's connections (RC-130-09), over trees in memory: each has its
//! own, named by its number, in the drive bar only while a tab shows it, and what runs in one is
//! told in time when rCommander ends.

use std::{fs, path::Path, sync::atomic::Ordering, time::Duration};

use rc_ops::{ErrorPolicy, JobId, JobOptions, JobState, RetryPolicy};
use rc_plugin_host::codes;
use rc_plugin_types::{Failure, FailureKind};
use rc_vfs::{BackendId, TreeFeatures};
use tokio::io::AsyncWriteExt as _;

use super::test_support::{FULL, FakeTree, at_connection};
use crate::{
    Command, DriveGroup, Engine, PanelId, TransferRequest,
    test_support::{engine, expect_drives, expect_jobs, expect_panel},
};

fn go(path: &str) -> Command {
    Command::Navigate {
        panel: Some(PanelId::Left),
        path: path.to_owned(),
    }
}

async fn drive_ids(engine: &Engine) -> Vec<String> {
    let drives = engine
        .dispatch(Command::ListDrives { refresh: false })
        .await
        .expect("listed");
    expect_drives(drives)
        .into_iter()
        .filter(|drive| drive.group == DriveGroup::Plugins)
        .map(|drive| drive.id)
        .collect()
}

#[tokio::test]
async fn a_connection_is_named_by_its_number() {
    let (_root, engine) = engine(&[]).await;
    let _backups = FakeTree::connected(&engine, 7, "Backups");
    for (written, path) in [
        ("mem://7/", "/"),
        ("mem://7", "/"),
        ("MEM://7/a/../b", "/b"),
    ] {
        assert_eq!(
            engine.locate_tree(written).await,
            Some(at_connection(7, path)),
            "{written}"
        );
    }
    let location = engine.tree_location(&at_connection(7, "/b/c"));
    assert_eq!(location.as_deref(), Some("mem://7/b/c"));
    for (written, code) in [
        ("mem:///", "plugin_connection_needed"),
        ("mem:///a", "plugin_connection_needed"),
        ("mem://Backups/", "plugin_connection_needed"),
        ("mem://+7/", "plugin_connection_needed"),
        ("mem://7:80/", "plugin_connection_needed"),
        ("mem://8/", "plugin_connection_not_found"),
    ] {
        assert_eq!(engine.locate_tree(written).await, None, "{written}");
        let refused = engine.dispatch(go(written)).await.expect_err(written);
        assert_eq!(refused.code(), code, "{written}");
    }
}

/// Two connections of one plugin share nothing: neither their files nor their stores.
#[tokio::test]
async fn each_connection_has_a_tree_of_its_own() {
    let (_root, engine) = engine(&[]).await;
    let one = FakeTree::connected(&engine, 7, "Backups");
    let other = FakeTree::connected(&engine, 8, "Photos");
    one.file("/a.txt", b"one");
    other.file("/b.txt", b"other");
    let shown = expect_panel(engine.dispatch(go("mem://7/")).await.expect("shown"));
    assert_eq!(shown.path, at_connection(7, "/"));
    assert!(!one.calls().is_empty());
    assert!(other.calls().is_empty(), "the other one was not asked");

    let copy = Command::OpsCopy(TransferRequest {
        panel: None,
        sources: vec!["mem://7/a.txt".to_owned()],
        target: Some("mem://8/".to_owned()),
        options: JobOptions::default(),
        rename_mask: None,
    });
    let job = expect_jobs(engine.dispatch(copy).await.expect("queued")).remove(0);
    let done = tokio::time::timeout(Duration::from_secs(20), engine.ops().wait(job.id))
        .await
        .expect("in time")
        .expect("known");
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    assert_eq!(other.bytes("/a.txt").as_deref(), Some(&b"one"[..]));
    assert!(!one.has("/b.txt"));
}

/// A connection in a folder has a button only while a tab shows it, and opens by its id before.
#[tokio::test]
async fn the_drive_bar_has_a_connection_while_a_tab_shows_it() {
    let (_root, engine) = engine(&[]).await;
    let _backups = FakeTree::connected(&engine, 7, "Backups");
    assert!(drive_ids(&engine).await.is_empty());
    let opened = engine
        .dispatch(Command::ChangeDrive {
            panel: Some(PanelId::Left),
            drive: "plugin:test.memory:7".to_owned(),
        })
        .await
        .expect("opened");
    assert_eq!(expect_panel(opened).path, at_connection(7, "/"));
    assert_eq!(drive_ids(&engine).await, ["plugin:test.memory:7"]);

    engine.uproot_for_test().await;
    let left = engine.state().panel(PanelId::Left).path.clone();
    assert_eq!(left.backend, BackendId::Local, "a panel leaves it");
    assert!(drive_ids(&engine).await.is_empty());
}

/// Starts a copy of 8 MiB into connection 7 and waits until `backups` is asked to write it.
async fn upload(root: &Path, engine: &Engine, backups: &FakeTree) -> JobId {
    fs::write(root.join("big.bin"), vec![7_u8; 8 * 1024 * 1024]).expect("write");
    let copy = Command::OpsCopy(TransferRequest {
        panel: None,
        sources: vec!["big.bin".to_owned()],
        target: Some("mem://7/".to_owned()),
        options: JobOptions::default(),
        rename_mask: None,
    });
    let job = expect_jobs(engine.dispatch(copy).await.expect("queued")).remove(0);
    let writes = || backups.calls().iter().any(|call| call.starts_with("write"));
    let started = async {
        while !writes() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(20), started)
        .await
        .expect("the upload starts");
    job.id
}

/// rCommander ends while a file goes up: the plugin is told by its source, takes back what it sent,
/// and nobody waits longer than for that.
#[tokio::test]
async fn an_upload_is_taken_back_as_rcommander_ends() {
    let (root, engine) = engine(&[]).await;
    let backups = FakeTree::connected(&engine, 7, "Backups");
    backups.hangs.store(true, Ordering::SeqCst);
    let job = upload(root.path(), &engine, &backups).await;

    tokio::time::timeout(Duration::from_secs(5), engine.return_all_leases())
        .await
        .expect("within what the window gives its last steps");
    let calls = backups.calls();
    assert!(
        calls.iter().any(|call| call.starts_with("abort /big.bin")),
        "{calls:?}"
    );
    assert!(!backups.has("/big.bin"));
    let ended = engine.ops().wait(job).await.expect("known");
    assert_eq!(ended.state, JobState::Cancelled, "{ended:?}");
    let refused = engine.dispatch(go("mem://7/")).await.expect_err("it ended");
    assert_eq!(refused.code(), "plugin_tree_missing");
}

/// A part on its way reads nothing of its source: the call itself is stopped, and the plugin takes
/// back what it sent, once more where that failed first.
#[tokio::test]
async fn a_part_in_flight_is_taken_back_as_rcommander_ends() {
    for failed in [0, 1] {
        let (root, engine) = engine(&[]).await;
        let backups = FakeTree::connected(&engine, 7, "Backups");
        backups.in_flight.store(true, Ordering::SeqCst);
        backups.aborts.store(failed, Ordering::SeqCst);
        let job = upload(root.path(), &engine, &backups).await;

        let started = std::time::Instant::now();
        engine.return_all_leases().await;
        let calls = backups.calls();
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "no longer than that takes: {calls:?}"
        );
        let named = |start: &str| calls.iter().filter(|call| call.starts_with(start)).count();
        assert_eq!(named("abort failed /big.bin"), failed, "{calls:?}");
        assert_eq!(named("abort /big.bin"), 1, "{calls:?}");
        let ended = engine.ops().wait(job).await.expect("known");
        assert_eq!(ended.state, JobState::Cancelled, "{ended:?}");
    }
}

/// What an earlier upload could not take back is tried again as rCommander ends, by the store that
/// knows of it.
#[tokio::test]
async fn what_was_left_behind_is_taken_back_as_rcommander_ends() {
    let (_root, engine) = engine(&[]).await;
    let backups = FakeTree::connected(&engine, 7, "Backups");
    backups.aborts.store(1, Ordering::SeqCst);
    let vfs = engine.vfs(&at_connection(7, "/")).expect("a tree");
    let mut out = vfs
        .open_write_sized(Path::new("/a"), rc_vfs::WriteMode::Truncate, 10)
        .await
        .expect("open");
    out.write_all(b"half").await.expect("into the pipe");
    let called = async |wanted: &str| {
        let asked = async {
            while !backups.calls().iter().any(|call| call.starts_with(wanted)) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(5), asked)
            .await
            .expect(wanted);
    };
    // Let go before the plugin is asked, a write never begins.
    called("write /a").await;
    drop(out);
    called("abort failed /a").await;
    engine.return_all_leases().await;
    let calls = backups.calls();
    assert!(calls.iter().any(|call| call == "abort /a"), "{calls:?}");
}

/// A file replaced while it is moved away stays where it is, and nothing is put together of both.
#[tokio::test]
async fn a_move_of_a_file_replaced_meanwhile_keeps_it() {
    let (root, engine) = engine(&[]).await;
    let backups = FakeTree::connected(&engine, 7, "Backups");
    let new = vec![2_u8; 3_000_000];
    backups.file("/a.bin", &vec![1_u8; 3_000_000]);
    backups.meanwhile("read /a.bin 2097152+", "/a.bin", &new);
    let request = Command::OpsMove(TransferRequest {
        panel: None,
        sources: vec!["mem://7/a.bin".to_owned()],
        target: Some(root.path().display().to_string()),
        options: JobOptions {
            on_error: ErrorPolicy::Skip,
            ..JobOptions::default()
        },
        rename_mask: None,
    });
    let job = expect_jobs(engine.dispatch(request).await.expect("queued")).remove(0);
    let done = tokio::time::timeout(Duration::from_secs(20), engine.ops().wait(job.id))
        .await
        .expect("in time")
        .expect("known");
    let codes: Vec<&str> = done
        .failures
        .iter()
        .map(|failure| failure.code.as_str())
        .collect();
    assert_eq!(codes, ["plugin_file_changed"], "{done:?}");
    assert!(backups.bytes("/a.bin").as_deref() == Some(&new[..]));
    assert!(!root.path().join("a.bin").exists());
}

/// RC-130-72: what the host says about a lost connection reaches the job as one, through the plugin's
/// answer to a write, and the file is sent again; a plugin's own failure is none.
#[tokio::test]
async fn an_upload_waits_for_the_lost_connection_of_its_plugin() {
    for (code, tries) in [
        (codes::PLUGIN_HTTP_FAILED, 3),
        (codes::PLUGIN_HTTP_TIME_BUDGET, 3),
        ("mem.archived", 1),
    ] {
        let (root, engine) = engine(&[]).await;
        engine.ops().set_retry(RetryPolicy {
            attempts: 2,
            delay: Duration::from_millis(5),
        });
        let features = TreeFeatures {
            append: false,
            rename: false,
            rename_folders: false,
            whole_writes: true,
            ..FULL
        };
        let fake = FakeTree::planted(&engine, features);
        for _ in 1..3 {
            fake.fail_at("write /big.bin", Failure::coded(FailureKind::Io, code));
        }
        let bytes = vec![7_u8; 3_000_000];
        fs::write(root.path().join("big.bin"), &bytes).expect("write");
        let copy = Command::OpsMove(TransferRequest {
            panel: None,
            sources: vec!["big.bin".to_owned()],
            target: Some("mem:///".to_owned()),
            options: JobOptions {
                on_error: ErrorPolicy::Skip,
                ..JobOptions::default()
            },
            rename_mask: None,
        });
        let job = expect_jobs(engine.dispatch(copy).await.expect("queued")).remove(0);
        let done = tokio::time::timeout(Duration::from_secs(20), engine.ops().wait(job.id))
            .await
            .expect("in time")
            .expect("known");
        assert_eq!(done.state, JobState::Completed, "{done:?}");
        let calls = fake.calls();
        let writes = calls.iter().filter(|call| call.starts_with("write /big"));
        assert_eq!(writes.count(), tries, "{code}: {calls:?}");
        let arrived = tries > 1;
        assert_eq!(done.failures.is_empty(), arrived, "{code}: {done:?}");
        let there = fake.bytes("/big.bin");
        assert!(there == arrived.then_some(bytes), "{code}");
        assert_eq!(root.path().join("big.bin").exists(), !arrived, "{code}");
    }
}
