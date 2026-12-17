//! A server's files as root through the engine: who may open them, the password, what an MCP call
//! may not, and that nothing falls back to the login's files.

use std::{
    io::Write,
    sync::{Arc, Mutex, PoisonError},
};

use rc_db::RootFiles;
#[cfg(unix)]
use rc_ops::{ConflictChoice, JobKind, JobOptions, JobSpec};
use rc_remote::testkit::{PASSWORD, Sudo, SudoRule};
use rc_vfs::VfsPath;

use super::super::tests::{Harness, harness_with};
use super::root_backend;
use crate::{
    Command, CommandClass, ConnectionId, Engine, EngineError, Outcome, PanelId,
    ProvidePasswordRequest, SecretParam, test_support,
};

/// Every log line of a test, at every level.
#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Write for Captured {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Captured {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap_or_else(PoisonError::into_inner)).into()
    }
}

pub(in super::super) struct Rooted {
    pub(in super::super) h: Harness,
    sudo: Sudo,
    disk: tempfile::TempDir,
}

/// The harness's server with a `sudo` of `rule`; only root sees `etc/shadowed`.
pub(in super::super) async fn rooted(rule: SudoRule) -> Rooted {
    let disk = tempfile::tempdir().expect("root's disk");
    for dir in ["root", "etc/shadowed", "home/tester"] {
        std::fs::create_dir_all(disk.path().join(dir)).expect("a folder");
    }
    std::fs::write(disk.path().join("root/mine.txt"), b"root's").expect("a file");
    let sudo = Sudo::new(rule, disk.path());
    let h = harness_with(|serve| {
        serve.sudo = Some(sudo.clone());
        let program = serve.root.join("usr/lib/openssh");
        std::fs::create_dir_all(&program).expect("folder");
        std::fs::write(program.join("sftp-server"), b"").expect("the program");
    })
    .await;
    Rooted { h, sudo, disk }
}

impl Rooted {
    pub(in super::super) fn engine(&self) -> &Engine {
        &self.h.engine
    }

    pub(in super::super) async fn option(&self, enabled: bool) {
        let files = RootFiles {
            enabled,
            server_path: None,
        };
        self.engine()
            .dispatch(Command::SetRootFiles {
                id: self.h.id,
                files,
            })
            .await
            .expect("set");
    }

    pub(in super::super) async fn drive(&self) -> Result<Outcome, EngineError> {
        self.engine().dispatch(drive(self.h.id)).await
    }

    async fn switch(&self, root: Option<bool>, remember: bool) -> Result<Outcome, EngineError> {
        self.engine().dispatch(switch(root, remember)).await
    }

    fn shown(&self) -> VfsPath {
        self.engine().panel(PanelId::Left).path
    }
}

fn drive(id: ConnectionId) -> Command {
    Command::ChangeDrive {
        panel: None,
        drive: format!("server:{id}"),
    }
}

fn switch(root: Option<bool>, remember: bool) -> Command {
    Command::PanelRootFiles {
        panel: None,
        root,
        folder: None,
        remember,
    }
}

fn code<T: std::fmt::Debug>(result: Result<T, EngineError>) -> &'static str {
    result.expect_err("refused").code()
}

#[tokio::test]
async fn off_by_default_and_the_option_shows_roots_files() {
    let rooted = rooted(SudoRule::Free).await;
    rooted.drive().await.expect("the login's files");
    assert!(!rooted.shown().backend.is_root());
    assert!(rooted.sudo.seen().commands.is_empty(), "nothing asked sudo");

    rooted.option(true).await;
    rooted.drive().await.expect("root's files");
    assert_eq!(rooted.shown().backend, root_backend(rooted.h.id));

    rooted.option(false).await;
    let refused = rooted
        .engine()
        .dispatch(Command::Refresh { panel: None })
        .await;
    assert_eq!(code(refused), "root_files_off");
    assert!(
        rooted.shown().backend.is_root(),
        "the tab turns into nothing else"
    );
}

#[tokio::test]
async fn a_tab_turns_to_root_and_back_for_this_run_or_for_good() {
    let rooted = rooted(SudoRule::Password(PASSWORD.to_owned())).await;
    rooted.drive().await.expect("the login's files");
    let folder = rooted.shown().path;
    rooted.switch(None, false).await.expect("root's files");
    assert_eq!(
        rooted.shown(),
        VfsPath {
            backend: root_backend(rooted.h.id),
            path: folder.clone(),
        }
    );
    assert_eq!(rooted.sudo.seen().passwords, [PASSWORD, PASSWORD]);
    let db = rooted.engine().db().expect("db").clone();
    let stored = async || db.root_files(rooted.h.id).await.expect("read").enabled;
    assert!(!stored().await, "for this run");

    rooted.switch(None, false).await.expect("the login's again");
    assert!(!rooted.shown().backend.is_root());
    assert_eq!(rooted.shown().path, folder);
    rooted.switch(Some(true), true).await.expect("root's files");
    assert!(stored().await, "remembered");
}

#[tokio::test]
async fn a_wrong_password_is_tried_once_until_a_person_acts() {
    let rooted = rooted(SudoRule::Password("another".to_owned())).await;
    rooted.option(true).await;
    assert_eq!(code(rooted.drive().await), "root_files_wrong_password");
    assert_eq!(rooted.shown().backend, rc_vfs::BackendId::Local);
    let path = VfsPath {
        backend: root_backend(rooted.h.id),
        path: "/root".into(),
    };
    for _ in 0..3 {
        let opened = rooted.engine().open_vfs(&path, true).await;
        assert_eq!(
            opened.map(|_| ()).map_err(|error| error.code()),
            Err("root_files_wrong_password")
        );
    }
    assert_eq!(rooted.sudo.seen().passwords.len(), 1);
    assert_eq!(code(rooted.drive().await), "root_files_wrong_password");
    assert_eq!(
        rooted.sudo.seen().passwords.len(),
        2,
        "the person tried again"
    );
}

#[tokio::test]
async fn a_password_that_is_not_stored_is_asked_for_and_not_kept() {
    let rooted = rooted(SudoRule::Password("typed-canary".to_owned())).await;
    rooted.drive().await.expect("the login's files");
    rooted
        .engine()
        .dispatch(test_support::clear_secret(
            rooted.h.id,
            crate::SecretKind::Password,
        ))
        .await
        .expect("no password stored");
    let asked = rooted.switch(Some(true), false).await;
    assert_eq!(code(asked), "login_password_needed");
    rooted
        .engine()
        .dispatch(Command::ProvidePassword(ProvidePasswordRequest {
            connection_id: rooted.h.id,
            password: SecretParam::from("typed-canary"),
            store: false,
        }))
        .await
        .expect("typed");
    rooted
        .switch(Some(true), false)
        .await
        .expect("root's files");
    assert!(rooted.shown().backend.is_root());
    assert!(rooted.engine().typed_password(rooted.h.id).is_none());
}

#[tokio::test]
async fn no_sudo_is_an_error_and_never_the_logins_files() {
    let rooted = rooted(SudoRule::Missing).await;
    rooted.drive().await.expect("the login's files");
    let before = rooted.shown();
    assert_eq!(
        code(rooted.switch(Some(true), true).await),
        "root_files_no_sudo"
    );
    assert_eq!(rooted.shown(), before);
    let stored = rooted.engine().db().expect("db").root_files(rooted.h.id);
    assert!(!stored.await.expect("read").enabled, "not remembered");
    rooted.option(true).await;
    assert_eq!(code(rooted.drive().await), "root_files_no_sudo");
    assert_eq!(rooted.shown(), before);
}

#[tokio::test]
async fn an_mcp_call_never_turns_to_root() {
    let rooted = rooted(SudoRule::Free).await;
    let engine = rooted.engine();
    for command in [
        switch(Some(true), false),
        Command::SetRootFiles {
            id: rooted.h.id,
            files: RootFiles {
                enabled: true,
                server_path: None,
            },
        },
    ] {
        assert_eq!(code(engine.dispatch_mcp(command).await), "gui_only");
    }
    // Also where a person switched the option on, its way to the server is the login's.
    rooted.option(true).await;
    engine
        .dispatch_mcp(drive(rooted.h.id))
        .await
        .expect("the login's files");
    assert!(!rooted.shown().backend.is_root());
    assert!(rooted.sudo.seen().commands.is_empty());
}

#[tokio::test]
async fn a_writing_mcp_call_beside_roots_files_is_a_destructive_one() {
    let rooted = rooted(SudoRule::Free).await;
    let engine = rooted.engine();
    let judge = |class| engine.judge_root(class, crate::McpJudged::default());
    let (class, judged) = judge(CommandClass::Write);
    assert_eq!(class, CommandClass::Write);
    rooted.option(true).await;
    rooted.drive().await.expect("root's files");
    assert_eq!(judge(CommandClass::Write).0, CommandClass::Destructive);
    assert_eq!(judge(CommandClass::Read).0, CommandClass::Read);
    // Judged before the person's tab turned to root: refused, not run, until asked again.
    let call = engine.dispatch_mcp(Command::Refresh { panel: None });
    let call = crate::with_mcp_judged(judged, call);
    let (refused, wants) = crate::with_mcp_root_watch(call).await;
    assert_eq!(code(refused), "root_files_ask");
    assert_eq!(wants.refused, Some((rooted.h.id, true)));
}

#[tokio::test]
async fn a_written_location_keeps_whose_files_are_meant() {
    let rooted = rooted(SudoRule::Free).await;
    rooted.option(true).await;
    rooted.drive().await.expect("root's files");
    rooted
        .engine()
        .dispatch(Command::Navigate {
            panel: None,
            path: "sftp://box/etc/shadowed".to_owned(),
        })
        .await
        .expect("root's folder");
    assert!(rooted.shown().backend.is_root());
    let local = VfsPath::local(rooted.disk.path());
    let elsewhere = rooted
        .engine()
        .locate(&local, "sftp://box/etc")
        .await
        .expect("a location");
    assert!(!elsewhere.backend.is_root());
}

#[tokio::test]
async fn the_server_program_is_held_to_plain_letters() {
    let rooted = rooted(SudoRule::Free).await;
    let set = |path: &str| {
        let files = RootFiles {
            enabled: true,
            server_path: Some(path.to_owned()),
        };
        rooted.engine().dispatch(Command::SetRootFiles {
            id: rooted.h.id,
            files,
        })
    };
    assert_eq!(code(set("/bin/sh -c id").await), "root_server_path_invalid");
    let Ok(Outcome::RootFiles(of)) = set(" ").await else {
        panic!("set");
    };
    assert_eq!(of.files.server_path, None);
}

/// Every kind of change a panel starts, as root: what an overwritten file had stays, and the
/// login's own files are never touched.
#[cfg(unix)]
#[tokio::test]
async fn copies_deletes_and_folders_are_roots() {
    use std::os::unix::fs::PermissionsExt as _;

    let rooted = rooted(SudoRule::Free).await;
    rooted.option(true).await;
    rooted.drive().await.expect("root's files");
    let engine = rooted.engine();
    let on_disk = |name: &str| rooted.disk.path().join(name);
    std::fs::write(on_disk("etc/app.conf"), b"old").expect("a file");
    std::fs::set_permissions(
        on_disk("etc/app.conf"),
        std::fs::Permissions::from_mode(0o640),
    )
    .expect("rights");
    let navigate = |path: String| Command::Navigate { panel: None, path };
    engine
        .dispatch(navigate("sftp://box/etc".to_owned()))
        .await
        .expect("root's folder");

    let here = tempfile::tempdir().expect("a local folder");
    std::fs::write(here.path().join("app.conf"), b"new").expect("a file");
    let up = JobSpec {
        kind: JobKind::Copy {
            sources: vec![VfsPath::local(here.path().join("app.conf"))],
            target: rooted.shown(),
        },
        options: JobOptions {
            on_conflict: Some(ConflictChoice::Overwrite),
            ..JobOptions::default()
        },
    };
    let run = async |spec: JobSpec| {
        let job = engine.ops().submit(spec).expect("queued");
        let done = engine.ops().wait(job.id).await.expect("ends");
        assert!(done.failures.is_empty(), "{:?}", done.failures);
    };
    run(up).await;
    assert_eq!(
        std::fs::read(on_disk("etc/app.conf")).expect("read"),
        b"new"
    );
    let mode = std::fs::metadata(on_disk("etc/app.conf")).expect("a file");
    assert_eq!(mode.permissions().mode() & 0o7777, 0o640);

    let made = JobKind::Mkdir {
        path: rooted.shown().join("made"),
    };
    run(JobSpec {
        kind: made,
        options: JobOptions::default(),
    })
    .await;
    assert!(on_disk("etc/made").is_dir());
    assert!(
        !rooted.h.served.path().join("etc").exists(),
        "not the login's"
    );

    let delete = JobSpec {
        kind: JobKind::Delete {
            sources: vec![rooted.shown().join("app.conf")],
            mode: rc_ops::DeleteMode::Permanent,
        },
        options: JobOptions::default(),
    };
    run(delete).await;
    assert!(!on_disk("etc/app.conf").exists());
    let left: Vec<_> = std::fs::read_dir(on_disk("etc"))
        .expect("listed")
        .map(|entry| entry.expect("an entry").file_name())
        .collect();
    assert_eq!(left.len(), 2, "no part file stays: {left:?}");
}

/// The password reaches `sudo` and nothing else: no log line at any level, no answer, no error.
#[tokio::test]
async fn the_password_is_in_no_log_and_no_answer() {
    let captured = Captured::default();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer({
            let captured = captured.clone();
            move || captured.clone()
        })
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);
    for right in [true, false] {
        let asked = if right { PASSWORD } else { "another" };
        let rooted = rooted(SudoRule::Password(asked.to_owned())).await;
        rooted.option(true).await;
        let answer = format!("{:?}", rooted.drive().await);
        assert!(!answer.contains(PASSWORD), "{answer}");
        assert_eq!(rooted.sudo.seen().passwords[0], PASSWORD);
    }
    let text = captured.text();
    assert!(
        text.contains("rc_remote") || text.contains("rc_engine"),
        "captured"
    );
    assert!(!text.contains(PASSWORD), "in the log");
}
