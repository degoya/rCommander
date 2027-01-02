//! One command that hangs or panics, and the commands behind it.

use rc_engine::{
    AuthMethod, Command, ConnectionDraft, ConnectionKind, CursorStep, FileDialog, Outcome,
};
use tokio::sync::mpsc::{self, UnboundedSender};

use super::*;
use crate::app::harness::{Harness, headless_engine};

const LEFT: PanelId = PanelId::Left;

fn job(command: Command) -> Job {
    Job {
        panel: LEFT,
        commands: vec![command],
    }
}

/// A queue in which `SelectAll` panics and `DeselectAll` takes longer than the
/// watch waits.
async fn queue() -> (tempfile::TempDir, UnboundedSender<Job>, Watch) {
    let root = tempfile::tempdir().expect("temp dir");
    let (jobs, receiver) = mpsc::unbounded_channel();
    let mut watch = Watch::new(headless_engine(root.path()).await, receiver);
    watch.run = |engine, job| {
        Box::pin(async move {
            match job.commands.first() {
                Some(Command::SelectAll { .. }) => panic!("a command that breaks"),
                Some(Command::DeselectAll { .. }) => time::sleep(Duration::from_secs(1)).await,
                _ => {}
            }
            run_job(&engine, job).await
        })
    };
    (root, jobs, watch)
}

fn step() -> Job {
    job(Command::MoveCursor {
        panel: None,
        step: CursorStep::Down,
    })
}

#[tokio::test]
async fn a_command_that_panics_leaves_the_others_running() {
    let (_root, jobs, watch) = queue().await;
    jobs.send(job(Command::SelectAll { panel: None }))
        .expect("open");
    jobs.send(step()).expect("open");
    let (broke, watch) = watch.next().await.expect("an answer");
    assert!(
        matches!(broke, Message::Done(LEFT, Err("command_broke"))),
        "{broke:?}"
    );
    let (after, _) = watch.next().await.expect("the next command's answer");
    assert!(matches!(after, Message::Done(LEFT, Ok(()))), "{after:?}");
}

#[tokio::test]
async fn a_command_that_hangs_is_told_once_and_the_others_follow_it() {
    let (_root, jobs, mut watch) = queue().await;
    watch.slow = Duration::from_millis(50);
    jobs.send(job(Command::DeselectAll { panel: None }))
        .expect("open");
    jobs.send(step()).expect("open");
    let (told, watch) = watch.next().await.expect("an answer");
    assert!(
        matches!(told, Message::JobSlow(LEFT, Slow::Waits(Some(_)))),
        "{told:?}"
    );
    let (over, watch) = watch.next().await.expect("its end");
    assert!(
        matches!(over, Message::JobSlow(LEFT, Slow::Over)),
        "{over:?}"
    );
    let (ended, watch) = watch.next().await.expect("its end");
    assert!(matches!(ended, Message::Done(LEFT, Ok(()))), "{ended:?}");
    let (after, _) = watch.next().await.expect("the next command's answer");
    assert!(matches!(after, Message::Done(LEFT, Ok(()))), "{after:?}");
}

/// Escape ends what the system does not answer; what waited behind it runs.
#[tokio::test]
async fn escape_ends_a_command_that_hangs() {
    let (_root, jobs, mut watch) = queue().await;
    watch.slow = Duration::from_millis(50);
    jobs.send(job(Command::DeselectAll { panel: None }))
        .expect("open");
    jobs.send(step()).expect("open");
    let (told, watch) = watch.next().await.expect("an answer");
    let (_app_root, mut harness) = Harness::temp().await;
    harness.send(told).await;
    assert_eq!(harness.app.slow.text(), Some(t!("status.job_slow")));
    harness.press("Escape").await;
    let (over, watch) = watch.next().await.expect("its end");
    harness.send(over).await;
    assert_eq!(harness.app.slow.text(), None);
    let (ended, watch) = watch.next().await.expect("its answer");
    assert!(
        matches!(ended, Message::Done(LEFT, Err("cancelled"))),
        "{ended:?}"
    );
    let (after, _) = watch.next().await.expect("the next command's answer");
    assert!(matches!(after, Message::Done(LEFT, Ok(()))), "{after:?}");
}

#[test]
fn only_what_changes_nothing_may_be_ended() {
    assert!(harmless(&Command::OpenEntry { panel: None }));
    assert!(harmless(&Command::ChangeDrive {
        panel: None,
        drive: "N:".into()
    }));
    assert!(!harmless(&Command::OpsMkdir {
        panel: None,
        path: "a".into()
    }));
}

/// Beside a slow job of the left panel: the right panel's, and the change to it.
#[test]
fn a_slow_job_holds_its_own_panel_only() {
    let held = [LEFT];
    let of = |panel, command| Job {
        panel,
        commands: vec![command],
    };
    let refresh = Command::Refresh { panel: None };
    assert!(passes(&of(PanelId::Right, refresh.clone()), &held));
    assert!(!passes(&of(LEFT, refresh), &held));
    let swap = Command::SwapPanels(Default::default());
    assert!(!passes(&of(PanelId::Right, swap), &held));
}

/// The right panel opens a server that takes the connection and never says a word (RC-130-110: what
/// the owner had open when no function key worked); F5 in the left one opens its dialog all the same.
#[tokio::test]
async fn a_silent_server_in_one_panel_leaves_the_other_its_keys() {
    let (_root, harness) = Harness::temp_with_db().await;
    let engine = harness.app.engine().clone();
    let server = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = server.local_addr().expect("address").port();
    let created = engine
        .dispatch(Command::CreateConnection {
            folder_id: None,
            connection: ConnectionDraft {
                kind: ConnectionKind::Ftp,
                port: Some(i64::from(port)),
                auth_method: AuthMethod::Anonymous,
                ..ConnectionDraft::new("silent", "127.0.0.1")
            },
        })
        .await;
    let Ok(Outcome::Connection { connection }) = created else {
        panic!("a connection, got {created:?}");
    };
    let (jobs, receiver) = mpsc::unbounded_channel();
    let mut watch = Watch::new(engine.clone(), receiver);
    watch.slow = Duration::from_millis(50);
    let panel = PanelId::Right;
    let commands = vec![Command::ChangeDrive {
        panel: Some(panel),
        drive: format!("server:{}", connection.id),
    }];
    jobs.send(Job { panel, commands }).expect("open");
    jobs.send(job(Command::FileDialog {
        panel: Some(LEFT),
        dialog: FileDialog::Copy,
    }))
    .expect("open");
    let opened = async {
        let mut watch = watch;
        loop {
            let (message, next) = watch.next().await.expect("an answer");
            watch = next;
            if matches!(message, Message::Done(LEFT, Ok(()))) {
                return;
            }
        }
    };
    time::timeout(Duration::from_secs(5), opened)
        .await
        .expect("F5 waits for the other panel's server");
}
