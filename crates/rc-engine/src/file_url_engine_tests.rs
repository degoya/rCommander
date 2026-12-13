//! RC-120-51: `file:///<path>` leads to this machine from where no written path does - from
//! inside an archive and from a server's panel - in `panel.navigate` and as the written target
//! of `ops.copy`; and nothing the engine answers writes the scheme out.

use std::path::Path;

use rc_ops::{JobOptions, JobSnapshot, JobState};
use rc_vfs::{BackendId, VfsPath};

use crate::{
    Command, Engine, EngineError, Outcome, PanelId, TransferRequest, archives::tests::engine_beside,
};

/// `path` as a `file://` location: `/tmp/x` is `file:///tmp/x`, `C:\x` is `file:///C:/x`.
fn url_of(path: &Path) -> String {
    let text = path.display().to_string().replace('\\', "/");
    if text.starts_with('/') {
        format!("file://{text}")
    } else {
        format!("file:///{text}")
    }
}

/// [`url_of`] with `localhost` as its host.
fn url_with_host(path: &Path) -> String {
    url_of(path).replacen("file://", "FILE://localhost", 1)
}

/// [`url_of`] for `name` in `folder`, every byte of the name escaped.
fn url_escaped(folder: &Path, name: &str) -> String {
    let escaped: String = name.bytes().map(|byte| format!("%{byte:02X}")).collect();
    format!("{}/{escaped}", url_of(folder))
}

async fn navigate(
    engine: &Engine,
    panel: PanelId,
    path: impl Into<String>,
) -> Result<Outcome, EngineError> {
    engine
        .dispatch(Command::Navigate {
            panel: Some(panel),
            path: path.into(),
        })
        .await
}

fn copy(sources: &[&str], target: String) -> Command {
    Command::OpsCopy(TransferRequest {
        panel: Some(PanelId::Left),
        sources: sources.iter().map(|name| (*name).to_owned()).collect(),
        target: Some(target),
        options: JobOptions::default(),
        rename_mask: None,
    })
}

/// The jobs `queued` started, once they are over.
async fn finished(engine: &Engine, queued: Outcome) -> Vec<JobSnapshot> {
    let jobs = match queued {
        Outcome::Job(job) => vec![*job],
        Outcome::Jobs { jobs } => jobs,
        other => panic!("jobs, not {other:?}"),
    };
    let mut done = Vec::new();
    for job in jobs {
        done.push(engine.ops().wait(job.id).await.expect("finishes"));
    }
    done
}

/// Every way to write `folder/name`, each shown from `panel`, which stands at `from` (written
/// `back`) before each: the panel then shows the local folder, and the answer does not write
/// the scheme out.
async fn each_form_shows_the_local_folder(
    engine: &Engine,
    panel: PanelId,
    (from, back): (&VfsPath, &str),
    folder: &Path,
    name: &str,
) {
    let there = folder.join(name);
    for written in [
        url_of(&there),
        url_with_host(&there),
        url_escaped(folder, name),
    ] {
        let shown = navigate(engine, panel, written.clone())
            .await
            .unwrap_or_else(|error| panic!("{written}: {error}"));
        assert_eq!(
            engine.panel_path(panel),
            VfsPath::local(&there),
            "{written}"
        );
        let answer = format!("{shown:?}").to_lowercase();
        assert!(!answer.contains("file://"), "{written} answered {answer}");
        // Back to where no written path leaves from.
        navigate(engine, panel, back)
            .await
            .expect("back where it was");
        assert_eq!(&engine.panel_path(panel), from);
    }
}

#[tokio::test]
async fn from_inside_an_archive_a_file_url_shows_a_local_folder() {
    let (root, engine) = engine_beside("tree.zip").await;
    std::fs::create_dir(root.path().join("out dir")).expect("mkdir");
    navigate(&engine, PanelId::Left, "tree.zip")
        .await
        .expect("opens the archive");
    let inside = engine.panel_path(PanelId::Left);
    assert!(
        matches!(inside.backend, BackendId::Archive { .. }),
        "{inside:?}"
    );
    let archive = root.path().join("tree.zip").display().to_string();
    each_form_shows_the_local_folder(
        &engine,
        PanelId::Left,
        (&inside, &archive),
        root.path(),
        "out dir",
    )
    .await;

    // Another host, a relative path and a raw `?` are refused, and the panel stays.
    for written in ["file://nas/share", "file://out", "file:///tmp/a?b"] {
        let refused = navigate(&engine, PanelId::Left, written).await;
        assert_eq!(
            refused.expect_err("refused").code(),
            "invalid_params",
            "{written}"
        );
        assert_eq!(engine.panel_path(PanelId::Left), inside, "{written}");
    }
}

#[tokio::test]
async fn from_a_server_a_file_url_shows_a_local_folder() {
    let harness = crate::remote::sftp::tests::harness().await;
    let engine = &harness.engine;
    let here = tempfile::tempdir().expect("temp dir");
    std::fs::create_dir(here.path().join("out")).expect("mkdir");
    navigate(engine, PanelId::Left, "sftp://box/home/tester")
        .await
        .expect("shows the server");
    let server = engine.panel_path(PanelId::Left);
    assert!(
        matches!(server.backend, BackendId::Sftp { .. }),
        "{server:?}"
    );
    each_form_shows_the_local_folder(
        engine,
        PanelId::Left,
        (&server, "sftp://box/home/tester"),
        here.path(),
        "out",
    )
    .await;
    let refused = navigate(engine, PanelId::Left, "file://box/home/tester").await;
    assert_eq!(refused.expect_err("refused").code(), "invalid_params");
    assert_eq!(engine.panel_path(PanelId::Left), server);
}

/// Both panels inside the archive: a written target is read against the other panel, so a plain
/// path would be one in the archive (`archive_read_only`). The location is the local folder.
#[tokio::test]
async fn a_copy_out_of_an_archive_lands_at_a_file_url_target() {
    let (root, engine) = engine_beside("tree.zip").await;
    let out = root.path().join("out");
    std::fs::create_dir(&out).expect("mkdir");
    for panel in [PanelId::Left, PanelId::Right] {
        navigate(&engine, panel, "tree.zip")
            .await
            .expect("opens the archive");
    }
    let plain = engine
        .dispatch(copy(&["hello.txt"], "/out".to_owned()))
        .await;
    assert_eq!(plain.expect_err("refused").code(), "archive_read_only");

    let queued = engine
        .dispatch(copy(&["hello.txt"], url_escaped(root.path(), "out")))
        .await
        .expect("queued");
    let answer = format!("{queued:?}").to_lowercase();
    assert!(!answer.contains("file://"), "{answer}");
    for done in finished(&engine, queued).await {
        assert_eq!(done.state, JobState::Completed, "{done:?}");
    }
    assert_eq!(
        std::fs::read(out.join("hello.txt")).expect("copied out"),
        b"hello archive\n"
    );
}

/// Both panels on the server: the location as a target copies to this machine, never to the
/// server's folder of that name.
#[tokio::test]
async fn a_copy_from_a_server_lands_at_a_file_url_target() {
    let harness = crate::remote::sftp::tests::harness().await;
    let engine = &harness.engine;
    let here = tempfile::tempdir().expect("temp dir");
    let out = here.path().join("out");
    std::fs::create_dir(&out).expect("mkdir");
    for panel in [PanelId::Left, PanelId::Right] {
        navigate(engine, panel, "sftp://box/home/tester")
            .await
            .expect("shows the server");
    }
    for target in [url_of(&out), url_with_host(&out)] {
        let queued = engine
            .dispatch(copy(&["readme.txt"], target.clone()))
            .await
            .expect("queued");
        for done in finished(engine, queued).await {
            assert_eq!(done.state, JobState::Completed, "{target}: {done:?}");
        }
        let copied = out.join("readme.txt");
        assert_eq!(std::fs::read(&copied).expect("downloaded"), b"hello");
        std::fs::remove_file(&copied).expect("for the next form");
    }
    // Nothing of the local folder's name came about on the server.
    let served = harness.served.path();
    if let Ok(local_name) = out.strip_prefix("/") {
        assert!(!served.join(local_name).exists());
    }
    assert!(!served.join("home/tester/out").exists());
}
