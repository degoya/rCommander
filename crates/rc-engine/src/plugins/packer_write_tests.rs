//! Writing through an installed packer plugin (RC-120-40), the real runtime underneath: what the
//! plugin writes appears only when the new archive lists as it should; a crash, a time-out, a
//! cancel and a plugin that does something else leave everything as it was.

use std::{fs, path::Path, time::Duration};

use rc_ops::{ErrorPolicy, JobOptions, JobSnapshot, JobState, PackFormat, PackSettings};
use rc_plugin_host::{
    key_fingerprint, sha256_hex,
    test_support::{packer_package, signing_key},
    testbed::{
        SPIN, TRAP,
        packer::{BedEntry, Export, PackerBed, delete_copying, pack_first},
    },
};
use rc_vfs::PluginFormat;

use super::archive_tests::{ID, installed};
use crate::{Command, Engine, PanelId, test_support::expect_job};

fn tst() -> PluginFormat {
    PluginFormat::new("tst").expect("a format")
}

/// A packer whose every archive lists `a.txt` with five bytes, and whose `pack` runs `body`.
fn packing(body: String) -> PackerBed {
    PackerBed::new()
        .archive(&[BedEntry::file("", "a.txt", 5)], b"hello")
        .body(Export::Pack, body)
}

fn pack(root: &Path) -> Command {
    Command::ArchivePack {
        panel: None,
        sources: vec![root.join("a.txt").display().to_string()],
        target: Some(root.join("out/new.tst").display().to_string()),
        settings: PackSettings {
            format: PackFormat::Plugin { format: tst() },
            ..PackSettings::default()
        },
        options: JobOptions {
            on_error: ErrorPolicy::Cancel,
            ..JobOptions::default()
        },
    }
}

async fn run(engine: &Engine, command: Command) -> JobSnapshot {
    let job = expect_job(engine.dispatch(command).await.expect("queued"));
    tokio::time::timeout(Duration::from_secs(60), engine.ops().wait(job.id))
        .await
        .expect("in time")
        .expect("known")
}

fn left(dir: &Path) -> usize {
    fs::read_dir(dir).expect("list").count()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_plugin_packs_and_the_archive_appears_once_it_lists() {
    let files = [("a.txt", "hello"), ("out/", "")];
    let (root, engine) = installed(&files, &packing(pack_first())).await;
    let formats = engine.packer_formats().await;
    assert_eq!(formats.len(), 1);
    assert_eq!(formats[0].format, tst());
    assert_eq!(formats[0].extension, "tst");
    assert!(formats[0].pack && formats[0].delete && !formats[0].modify);
    // Its manifest does not name `level`: it is told what a pack uses when nobody chose one.
    assert!(!formats[0].level);
    assert_eq!(
        PackSettings::default().level,
        rc_plugin_api::packer::DEFAULT_LEVEL
    );
    let done = run(&engine, pack(root.path())).await;
    assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
    let packed = root.path().join("out/new.tst");
    assert_eq!(fs::read(packed).expect("the archive"), b"hello");
    assert_eq!(left(&root.path().join("out")), 1);
}

/// A crash with bytes written already, a plugin that never answers, and one that says it is done
/// having written an archive of something else.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_plugin_that_fails_leaves_no_archive() {
    let mut other = PackerBed::new()
        .archive(&[BedEntry::file("", "other.txt", 5)], b"hello")
        .body(Export::Pack, pack_first());
    let written = other.data(b"half");
    let half = format!(
        "(call $write_at (local.get 0) (i64.const 0) (i32.const {}) (i32.const {}) \
         (i32.const 0))\n{TRAP}",
        written.0, written.1
    );
    for (case, bed) in [
        ("a crash", packing(TRAP.to_owned())),
        ("a crash half way", packing(half)),
        ("no answer", packing(SPIN.to_owned())),
        ("another archive", other),
    ] {
        let files = [("a.txt", "hello"), ("out/", "")];
        let (root, engine) = installed(&files, &bed).await;
        let done = run(&engine, pack(root.path())).await;
        assert_eq!(done.state, JobState::Failed, "{case}");
        assert_eq!(done.failures.len(), 1, "{case}: {:?}", done.failures);
        assert_eq!(left(&root.path().join("out")), 0, "{case}");
        assert!(root.path().join("a.txt").is_file(), "{case}");
    }
}

/// The bed's `delete` copies the old archive: the entry is still there, so the old archive stays.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_entry_that_was_not_deleted_keeps_the_old_archive() {
    let bed = PackerBed::new()
        .archive(
            &[
                BedEntry::file("", "a.txt", 5),
                BedEntry::file("", "b.txt", 5),
            ],
            b"hello",
        )
        .body(Export::Delete, delete_copying());
    let (root, engine) = installed(&[("x.tst", "archive"), ("c.txt", "new")], &bed).await;
    let archive = root.path().join("x.tst");
    engine
        .dispatch(Command::Navigate {
            panel: Some(PanelId::Left),
            path: archive.display().to_string(),
        })
        .await
        .expect("inside the archive");
    let deleting = Command::ArchiveDelete {
        panel: Some(PanelId::Left),
        entries: vec!["a.txt".to_owned()],
        options: JobOptions {
            on_error: ErrorPolicy::Cancel,
            ..JobOptions::default()
        },
        delete_last_copies: false,
    };
    let before = left(root.path());
    let done = run(&engine, deleting).await;
    assert_eq!(done.state, JobState::Failed);
    assert_eq!(done.failures[0].code, "verify_failed");
    assert_eq!(fs::read(&archive).expect("read"), b"archive");
    assert_eq!(left(root.path()), before);
    // Its manifest does not name `modify`: refused before a job is made.
    let adding = Command::ArchiveAdd {
        panel: Some(PanelId::Right),
        sources: vec![root.path().join("c.txt").display().to_string()],
        target: Some(archive.display().to_string()),
        settings: rc_ops::UpdateSettings::default(),
        options: JobOptions::default(),
    };
    let refused = engine.dispatch(adding).await.expect_err("no modify");
    assert_eq!(refused.code(), "packer_feature_missing");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_the_plugin_its_format_is_not_packed() {
    let files = [("a.txt", "hello"), ("out/", "")];
    let (root, engine) = installed(&files, &packing(pack_first())).await;
    engine
        .dispatch(Command::DisablePlugin { id: ID.to_owned() })
        .await
        .expect("disabled");
    assert!(engine.packer_formats().await.is_empty());
    let refused = engine
        .dispatch(pack(root.path()))
        .await
        .expect_err("no plugin");
    assert_eq!(refused.code(), "unsupported");
    assert_eq!(left(&root.path().join("out")), 0);
}

/// A format is one plugin's: a second packer of it is refused and leaves nothing, its key
/// included; a newer version of the first is installed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_second_packer_of_a_format_is_refused() {
    const OTHER: &str = "019d0000-0000-7000-8000-0000000000c2";
    let (root, engine) = installed(&[], &PackerBed::new()).await;
    let key = signing_key(8);
    let bytes = packer_package(OTHER, "other-v1", &key, &PackerBed::new().build());
    let package = root.path().join("other.rcplug");
    fs::write(&package, &bytes).expect("write");
    let install = Command::InstallPlugin {
        path: package.display().to_string(),
        fingerprint: Some(key_fingerprint(&key.verifying_key())),
        digest: sha256_hex(&bytes),
    };
    let refused = engine.dispatch(install.clone()).await.expect_err("taken");
    assert_eq!(refused.code(), "plugin_format_taken");
    let keys = engine.db().expect("db").plugin_keys().await.expect("keys");
    assert!(keys.iter().all(|key| key.key_id != "other-v1"));
    engine
        .dispatch(Command::RemovePlugin {
            id: ID.to_owned(),
            version: "1.0.0".to_owned(),
        })
        .await
        .expect("removed");
    engine.dispatch(install).await.expect("the format is free");
}
