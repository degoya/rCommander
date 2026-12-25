//! A key sign-in set up on a real OpenSSH server (RC-130-82): `sshd` itself takes the line, with
//! its own view of owners and rights (`StrictModes`), and signs the key in without the password.

use rc_engine::{
    AuthMethod, AuthUsed, Command, ConnectionId, Engine, KeyLineState, KeyPlace, KeySetupOutcome,
    KeySetupPlan, KeySetupReport, KeySetupStep, KeySignIn, KeyTrouble, Outcome,
};

use crate::live::{Live, connect_trusting, connection, engine, workdir};
use crate::live_or_skip;

const ROLE: &str = "a";
const FILE: &str = "/home/tester/.ssh/authorized_keys";

async fn ask(engine: &Engine, id: ConnectionId) -> KeySetupPlan {
    match engine.dispatch(Command::KeySetup { id }).await {
        Ok(Outcome::KeySetup(outcome)) => match *outcome {
            KeySetupOutcome::Asked(plan) => plan,
            other => panic!("a question, got {other:?}"),
        },
        other => panic!("a question, got {other:?}"),
    }
}

async fn yes(engine: &Engine, plan: &KeySetupPlan) -> KeySetupReport {
    let command = Command::KeySetupAnswer {
        question: plan.question,
        accept: true,
    };
    match engine.dispatch(command).await {
        Ok(Outcome::KeySetup(outcome)) => match *outcome {
            KeySetupOutcome::Done(report) => report,
            other => panic!("a report, got {other:?}"),
        },
        other => panic!("a report, got {other:?}"),
    }
}

fn on_server(live: &Live, command: &str) -> String {
    live.ctl(&["exec", ROLE, command]).trim().to_owned()
}

/// The user's `.ssh` is this test's alone; no other test of the suite has one.
#[tokio::test]
#[ignore = "needs the servers of scripts/live-servers/sftp/run.sh"]
async fn openssh_takes_the_line_and_signs_the_key_in_alone() {
    let live = live_or_skip!();
    let dir = workdir();
    let (engine, db) = engine(dir.path()).await;
    let id = connection(&engine, &live, "live-a", ROLE).await;
    connect_trusting(&engine, id).await;
    on_server(&live, "rm -rf /home/tester/.ssh");

    let plan = ask(&engine, id).await;
    assert_eq!(plan.step, KeySetupStep::Append);
    assert!(!live.remote_exists(ROLE, "/home/tester/.ssh"), "only asked");
    let report = yes(&engine, &plan).await;
    assert_eq!(report.state, KeyLineState::Added);
    assert_eq!(report.sign_in, KeySignIn::Works);
    assert_eq!(on_server(&live, &format!("cat {FILE}")), plan.line);
    // Alpine's home directories carry the set-group-ID bit, which a folder made in one inherits
    // from the server's file system; it lets nobody in.
    assert_eq!(on_server(&live, "stat -c %a /home/tester"), "2755");
    assert_eq!(
        on_server(
            &live,
            &format!("stat -c '%a %U' /home/tester/.ssh {FILE} | tr '\\n' ' '")
        ),
        "2700 tester 600 tester"
    );
    let stored = db.connection(id).await.expect("there");
    assert_eq!(stored.auth_method, AuthMethod::Key);
    assert!(stored.secrets.has_password, "the password stays stored");

    engine
        .dispatch(Command::DisconnectSession { id })
        .await
        .expect("closed");
    let connected = engine.dispatch(Command::ConnectSession { id }).await;
    let Ok(Outcome::Session(status)) = connected else {
        panic!("a session, got {connected:?}");
    };
    assert!(
        matches!(status.login, Some(AuthUsed::Key { .. })),
        "{:?}",
        status.login
    );
    assert!(live.ctl(&["logs", ROLE]).contains("Accepted publickey"));

    // Again: the line is found, whatever its options, and no second one is written.
    on_server(&live, &format!("sed -i 's/^/no-pty /' {FILE}"));
    let again = ask(&engine, id).await;
    assert!(!again.new_key);
    assert_eq!(again.step, KeySetupStep::Present);
    assert_eq!(yes(&engine, &again).await.sign_in, KeySignIn::Works);
    assert_eq!(on_server(&live, &format!("wc -l < {FILE}")), "1");

    // Rights sshd refuses too are left to the person.
    on_server(&live, "chmod 777 /home/tester/.ssh");
    let KeySetupStep::ByHand(stop) = ask(&engine, id).await.step else {
        panic!("a line for the hand");
    };
    assert_eq!(
        (stop.place, stop.trouble),
        (KeyPlace::Folder, KeyTrouble::OpenToOthers)
    );
    assert_eq!(
        on_server(&live, "stat -c %a /home/tester/.ssh"),
        "777",
        "no rights are changed"
    );
    on_server(&live, "rm -rf /home/tester/.ssh");
}
