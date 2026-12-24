//! The bundled S3 plugin as it ships, in the engine and before a real server (RC-130-10): installed,
//! set up with its form, and files copied, moved, renamed and deleted by jobs.
//! `scripts/live-servers/s3/run.sh` builds the component and starts the server.

use rc_ops::{DeleteMode, ErrorPolicy, JobOptions, JobState};
use rc_vfs::{BackendId, Vfs, VfsError, VfsPath, WriteMode};

use super::*;
use crate::{DeleteRequest, TransferRequest, test_support::expect_jobs};

#[path = "plugin_connections_live_lost_tests.rs"]
mod lost;
#[path = "plugin_connections_live_scan_tests.rs"]
mod scan;

const S3: &str = "01a2a06f-2ecc-7a82-9e77-36c7a1aa139f";
const MANIFEST: &str = include_str!("../../../plugins/s3-storage/manifest.toml");

/// `None` outside the live run.
fn var(name: &str) -> Option<String> {
    std::env::var(format!("RC_LIVE_S3_{name}")).ok()
}

/// The plugin's package, with the fields the packager adds and signed by this test. It asks for
/// the release it ships with, which a branch before the version bump is not.
fn package(component: &[u8]) -> Vec<u8> {
    let key = signing_key(9);
    let own = MANIFEST.replace(
        "min_app_version = \"0.48.0\"",
        "min_app_version = \"0.1.0\"\nauthor = \"rCommander tests\"\nlicense = \"MIT\"",
    );
    let manifest = format!(
        "manifest_version = 1\nkey_id = \"store-v1\"\npublic_key = \"{}\"\n{own}",
        public_key_base64(&key)
    );
    let english = include_bytes!("../../../plugins/s3-storage/locales/en.json");
    let locales = [("en".to_owned(), english.to_vec())];
    rc_plugin_host::package_plugin(manifest.as_bytes(), component, &locales, Some(&key))
        .expect("a package")
}

/// Runs the jobs `command` starts to their end, asked nothing.
async fn run(engine: &Engine, command: Command) {
    for job in expect_jobs(engine.dispatch(command).await.expect("queued")) {
        let done = tokio::time::timeout(Duration::from_secs(60), engine.ops().wait(job.id))
            .await
            .expect("in time")
            .expect("known");
        assert_eq!(done.state, JobState::Completed, "{done:?}");
        assert!(done.failures.is_empty(), "{done:?}");
    }
}

fn transfer(source: &str, target: &str) -> TransferRequest {
    TransferRequest {
        panel: None,
        sources: vec![source.to_owned()],
        target: Some(target.to_owned()),
        options: JobOptions {
            on_error: ErrorPolicy::Skip,
            ..JobOptions::default()
        },
        rename_mask: None,
    }
}

async fn names(engine: &Engine, path: &str) -> Vec<String> {
    let panel = Some(PanelId::Left);
    let path = path.to_owned();
    let shown = engine.dispatch(Command::Navigate { panel, path }).await;
    shown.expect("shown");
    let listed = engine
        .dispatch(Command::ListDir { panel, path: None })
        .await;
    let Ok(Outcome::Listing { entries, .. }) = listed else {
        panic!("a listing, got {listed:?}");
    };
    let mut names: Vec<_> = entries.iter().map(|entry| entry.name.clone()).collect();
    names.sort();
    names
}

/// The plugin installed and a connection to the server saved; `None` without a server.
async fn connected() -> Option<(tempfile::TempDir, Engine, PluginConnectionId)> {
    let Some(address) = var("URL") else {
        eprintln!("skipped: no server (scripts/live-servers/s3/run.sh starts one)");
        return None;
    };
    Some(connected_at(&address).await)
}

/// [`connected`] by way of `address`.
async fn connected_at(address: &str) -> (tempfile::TempDir, Engine, PluginConnectionId) {
    let component = var("COMPONENT").expect("RC_LIVE_S3_COMPONENT");
    let read = |name: &str| var(name).expect(name);
    let (root, engine) = setup().await;
    let bytes = package(&std::fs::read(component).expect("the component"));
    let file = root.path().join("s3.rcplug");
    std::fs::write(&file, &bytes).expect("write");
    let install = Command::InstallPlugin {
        path: file.display().to_string(),
        fingerprint: Some(key_fingerprint(&signing_key(9).verifying_key())),
        digest: sha256_hex(&bytes),
    };
    engine.dispatch(install).await.expect("installed");
    let request = PluginConnectionRequest {
        plugin: S3.to_owned(),
        fields: [
            ("region".to_owned(), read("REGION")),
            ("bucket".to_owned(), read("BUCKET")),
        ]
        .into(),
        secrets: vec![
            secret("access_key", &read("KEY")),
            secret("secret_key", &read("SECRET")),
        ],
        ..backups(address)
    };
    let id = save(&engine, request).await.expect("saved");
    (root, engine, id)
}

#[tokio::test]
#[ignore = "needs the server of scripts/live-servers/s3/run.sh"]
async fn the_bundled_plugin_keeps_files_on_a_real_server() {
    let Some((root, engine, id)) = connected().await else {
        return;
    };
    let at = |path: &str| format!("s3://{id}/{path}");
    let local = |path: &str| root.path().join(path);
    let here = |path: &str| local(path).display().to_string();

    // More than one part, a name no address takes as it is, an empty file and a folder below.
    let large: Vec<u8> = (0..40 * 1024 * 1024_u32)
        .map(|at| (at / 997).to_le_bytes()[0])
        .collect();
    let files: [(&str, &[u8]); 4] = [
        ("large.bin", &large),
        ("50% a+b \u{e4}.txt", b"odd"),
        ("empty.txt", b""),
        ("sub/deep.txt", b"deep"),
    ];
    std::fs::create_dir_all(local("tree/sub")).expect("mkdir");
    std::fs::create_dir_all(local("back")).expect("mkdir");
    for (name, data) in files {
        std::fs::write(local("tree").join(name), data).expect("write");
    }
    run(&engine, Command::OpsCopy(transfer(&here("tree"), &at("")))).await;
    assert_eq!(
        names(&engine, &at("tree")).await,
        ["50% a+b \u{e4}.txt", "empty.txt", "large.bin", "sub"]
    );
    let back = here("back");
    run(&engine, Command::OpsCopy(transfer(&at("tree"), &back))).await;
    for (name, data) in files {
        let copied = std::fs::read(local("back/tree").join(name)).expect(name);
        assert!(copied == data, "{name}: {} bytes", copied.len());
    }

    // From folder to folder there, and home again as a move.
    let moved = transfer(&at("tree/large.bin"), &at("tree/sub"));
    run(&engine, Command::OpsMove(moved)).await;
    assert_eq!(
        names(&engine, &at("tree/sub")).await,
        ["deep.txt", "large.bin"]
    );
    let home = transfer(&at("tree/sub/large.bin"), &back);
    run(&engine, Command::OpsMove(home)).await;
    assert!(std::fs::read(local("back/large.bin")).expect("home") == large);
    assert_eq!(names(&engine, &at("tree/sub")).await, ["deep.txt"]);

    let delete = DeleteRequest {
        panel: None,
        sources: vec![at("tree")],
        mode: DeleteMode::Permanent,
        on_error: ErrorPolicy::Skip,
        queue: None,
        delete_last_copies: false,
    };
    run(&engine, Command::OpsDelete(delete)).await;
    let left = names(&engine, &at("")).await;
    assert!(!left.contains(&"tree".to_owned()), "{left:?}");
}

async fn put(vfs: &dyn Vfs, path: &std::path::Path, bytes: &[u8]) {
    let mut file = vfs
        .open_write(path, WriteMode::Truncate)
        .await
        .expect("open");
    file.write_all(bytes).await.expect("written");
    file.shutdown().await.expect("whole");
}

/// RC-130-13: a file replaced by one of the same size within the same second, which size and time
/// do not tell apart. A reading that goes on ends, and nothing is replaced or removed for it.
#[tokio::test]
#[ignore = "needs the server of scripts/live-servers/s3/run.sh"]
async fn a_file_replaced_within_the_same_second_is_another_version() {
    const SIZE: usize = 3 * 1024 * 1024;
    let Some((_root, engine, id)) = connected().await else {
        return;
    };
    names(&engine, &format!("s3://{id}/")).await;
    let file = VfsPath {
        backend: BackendId::Plugin {
            plugin: S3.to_owned(),
            connection_id: Some(id.0),
        },
        path: "/same-second.bin".into(),
    };
    let vfs = engine.vfs(&file).expect("the bucket");
    let vfs = vfs.as_ref();
    let path = file.path.as_path();
    let versions = vfs.versions().expect("the plugin knows versions");
    let (old, new) = (vec![1_u8; SIZE], vec![2_u8; SIZE]);
    let mut tries = 0;
    let first = loop {
        put(vfs, path, &old).await;
        let before = vfs.stat(path).await.expect("there");
        let first = versions.version(path).await.expect("asked");
        let first = first.expect("Garage has strong ETags");
        let mut stream = versions
            .open_read_version(path, 0, Some(&first))
            .await
            .expect("open");
        stream.read_exact(&mut [0; 1000]).await.expect("the head");
        put(vfs, path, &new).await;
        let failed = stream.read_to_end(&mut Vec::new()).await;
        let failed = VfsError::from_io(failed.expect_err("another version"), path);
        assert!(failed.is_file_changed(), "{failed}");
        let after = vfs.stat(path).await.expect("there");
        if (before.size, before.modified) == (after.size, after.modified) {
            break first;
        }
        tries += 1;
        assert!(tries < 20, "never both within a second");
    };

    let removed = versions.remove_version(path, &first).await;
    assert!(removed.expect_err("another version").is_file_changed());
    for size in [None, Some(3)] {
        let mut out = versions
            .open_write_version(path, &first, size)
            .await
            .expect("open");
        let written = match out.write_all(b"new").await {
            Ok(()) => out.shutdown().await,
            Err(error) => Err(error),
        };
        let failed = VfsError::from_io(written.expect_err("another version"), path);
        assert!(failed.is_file_changed(), "{failed}");
    }
    let there = versions.version(path).await.expect("asked").expect("known");
    let mut stream = versions
        .open_read_version(path, 0, Some(&there))
        .await
        .expect("open");
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.expect("read");
    assert!(bytes == new, "nothing of the other calls arrived");
    versions
        .remove_version(path, &there)
        .await
        .expect("removed");
    let gone = vfs.stat(path).await.expect_err("gone");
    assert!(matches!(gone, VfsError::NotFound { .. }), "{gone}");
}
