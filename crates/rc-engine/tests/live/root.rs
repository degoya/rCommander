//! A real server's files as root (RC-120-78): OpenSSH's `sftp-server` under a real `sudo`, with and
//! without a password, a wrong one, `requiretty` and a user it knows nothing of; an overwritten
//! file keeps its owner and rights.

use std::path::Path;

use rc_engine::{
    Command, ConflictChoice, ConnectionId, Engine, EngineError, JobOptions, JobState, Outcome,
    PanelId, RootFiles,
};
use rc_vfs::BackendId;

use crate::live::{Live, connect_trusting, connection, engine, finished, sftp, workdir};
use crate::live_or_skip;

/// A server each: two tests making logins at once would overwrite each other's `/etc/shadow`.
const WRITES: &str = "a";
const REFUSES: &str = "b";
const LIMIT: std::time::Duration = std::time::Duration::from_secs(60);

/// A login of its own on the server, with `rule` as its lines in the sudoers file.
fn login(live: &mut Live, role: &str, user: &str, rule: &str) {
    let password = live.password.clone();
    let rule = rule.replace("USER", user);
    live.ctl(&[
        "exec",
        role,
        &format!(
            "adduser -D -s /bin/sh {user} 2> /dev/null; echo '{user}:{password}' | chpasswd \
             && printf '%b' '{rule}' > /etc/sudoers.d/{user} && chmod 0440 /etc/sudoers.d/{user} \
             && visudo -c > /dev/null"
        ),
    ]);
    user.clone_into(&mut live.user);
}

async fn option(engine: &Engine, id: ConnectionId, server_path: Option<&str>) {
    let files = RootFiles {
        enabled: true,
        server_path: server_path.map(str::to_owned),
    };
    engine
        .dispatch(Command::SetRootFiles { id, files })
        .await
        .expect("set");
}

async fn drive(engine: &Engine, id: ConnectionId) -> Result<Outcome, EngineError> {
    engine
        .dispatch(Command::ChangeDrive {
            panel: Some(PanelId::Left),
            drive: format!("server:{id}"),
        })
        .await
}

#[tokio::test]
#[ignore = "needs the servers of scripts/live-servers/sftp/run.sh"]
async fn root_reads_writes_and_keeps_owner_and_rights() {
    for (user, rule) in [
        ("rootasked", "USER ALL=(ALL) ALL\\n"),
        ("rootfree", "USER ALL=(ALL) NOPASSWD: ALL\\n"),
    ] {
        let mut live = live_or_skip!();
        login(&mut live, WRITES, user, rule);
        let file = format!("/etc/{user}.conf");
        live.ctl(&[
            "exec",
            WRITES,
            &format!("echo old > {file} && chown nobody:daemon {file} && chmod 0640 {file}"),
        ]);
        let dir = workdir();
        let (engine, _db) = engine(dir.path()).await;
        let id = connection(&engine, &live, "live-root", WRITES).await;
        connect_trusting(&engine, id).await;
        option(&engine, id, None).await;
        drive(&engine, id).await.expect("root's files");
        let shown = engine.panel(PanelId::Left).path;
        // `sudo` keeps the folder the login starts in.
        assert_eq!(shown.path, Path::new(&format!("/home/{user}")));
        assert!(matches!(shown.backend, BackendId::Sftp { root: true, .. }));
        engine
            .dispatch(Command::Navigate {
                panel: Some(PanelId::Left),
                path: "/etc".to_owned(),
            })
            .await
            .expect("root's folder");

        let name = format!("{user}.conf");
        let new = dir.path().join(&name);
        std::fs::write(&new, b"new\n").expect("a file");
        let options = JobOptions {
            on_conflict: Some(ConflictChoice::Overwrite),
            ..JobOptions::default()
        };
        let request = rc_engine::TransferRequest {
            panel: Some(PanelId::Right),
            sources: vec![new.display().to_string()],
            target: Some(sftp("live-root", "/etc/")),
            options,
            rename_mask: None,
        };
        let Ok(Outcome::Job(job)) = engine.dispatch(Command::OpsCopy(request)).await else {
            panic!("a job");
        };
        let done = finished(&engine, job.id, LIMIT).await;
        assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
        let now = live.ctl(&[
            "exec",
            WRITES,
            &format!("stat -c '%U:%G %a' {file}; cat {file}"),
        ]);
        assert_eq!(now, "nobody:daemon 640\nnew\n", "{user}");

        std::fs::remove_file(&new).expect("removed");
        let request = rc_engine::TransferRequest {
            panel: Some(PanelId::Left),
            sources: vec![name],
            target: Some(dir.path().display().to_string()),
            options,
            rename_mask: None,
        };
        let Ok(Outcome::Job(job)) = engine.dispatch(Command::OpsCopy(request)).await else {
            panic!("a job");
        };
        let done = finished(&engine, job.id, LIMIT).await;
        assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
        assert_eq!(std::fs::read(&new).expect("copied back"), b"new\n");
    }
}

#[tokio::test]
#[ignore = "needs the servers of scripts/live-servers/sftp/run.sh"]
async fn each_refusal_of_a_real_sudo_has_its_code() {
    for (user, rule, path, code) in [
        (
            "rootwrong",
            "Defaults:USER targetpw\\nUSER ALL=(ALL) ALL\\n",
            None,
            "root_files_wrong_password",
        ),
        (
            "roottty",
            "Defaults:USER requiretty\\nUSER ALL=(ALL) NOPASSWD: ALL\\n",
            None,
            "root_files_needs_terminal",
        ),
        ("rootnone", "", None, "root_files_not_allowed"),
        (
            "rootother",
            "USER ALL=(ALL) NOPASSWD: /bin/ls\\n",
            None,
            "root_files_not_allowed",
        ),
        (
            "rootpath",
            "USER ALL=(ALL) NOPASSWD: ALL\\n",
            Some("/opt/no/sftp-server"),
            "root_files_no_sftp_server",
        ),
    ] {
        let mut live = live_or_skip!();
        login(&mut live, REFUSES, user, rule);
        let dir = workdir();
        let (engine, _db) = engine(dir.path()).await;
        let id = connection(&engine, &live, "live-root", REFUSES).await;
        connect_trusting(&engine, id).await;
        option(&engine, id, path).await;
        let refused = drive(&engine, id).await.expect_err("refused");
        assert_eq!(refused.code(), code, "{user}: {refused}");
        let shown = engine.panel(PanelId::Left).path;
        assert_eq!(shown.backend, BackendId::Local, "{user}: nothing instead");
    }
}
