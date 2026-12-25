//! A key sign-in set up on the in-process server: the way that works, a no, and what is left
//! after every break - the old sign-in works, and doing it again finishes the job with one line.

use std::{fs, os::unix::fs::PermissionsExt as _, path::PathBuf};

use rc_remote::{
    sftp::{KeyPlace, KeyStop, KeyTrouble},
    testkit::{CLIENT_ED25519, ServerOptions, SftpFaults, SftpServe, TestServer, host_key_a},
};
use rc_vault::ExposeSecret as _;

use super::super::super::jump_test_support::Bench;
use super::*;
use crate::{AuthUsed, Command, SecretParam, SessionPrefs};

struct Server {
    bench: Bench,
    server: TestServer,
    disk: tempfile::TempDir,
    faults: SftpFaults,
    id: ConnectionId,
}

impl Server {
    /// A server with a home directory and no `.ssh`, and a connection to it by password. It takes
    /// the keys of its `authorized_keys` when `takes_keys`, else none.
    async fn start(takes_keys: bool) -> Self {
        let disk = tempfile::tempdir().expect("served directory");
        let home = disk.path().join("home/tester");
        fs::create_dir_all(&home).expect("home");
        mode(&home, 0o755);
        let serve = SftpServe {
            home: "/home/tester".to_owned(),
            ..SftpServe::new(disk.path())
        };
        let faults = serve.faults.clone();
        let server = TestServer::start(ServerOptions {
            authorized: Vec::new(),
            authorized_keys: takes_keys.then(|| home.join(".ssh/authorized_keys")),
            sftp: Some(serve),
            direct_tcpip: true,
            ..ServerOptions::new(host_key_a())
        })
        .await;
        let bench = Bench::new().await;
        let id = bench.connection("box", server.port, None, true).await;
        Self {
            bench,
            server,
            disk,
            faults,
            id,
        }
    }

    fn folder(&self) -> PathBuf {
        self.disk.path().join("home/tester/.ssh")
    }

    fn file(&self) -> PathBuf {
        self.folder().join("authorized_keys")
    }

    fn content(&self) -> String {
        fs::read_to_string(self.file()).expect("the file")
    }

    async fn ask(&self) -> KeySetupPlan {
        let command = Command::KeySetup { id: self.id };
        match self.bench.engine.dispatch(command).await {
            Ok(Outcome::KeySetup(outcome)) => match *outcome {
                KeySetupOutcome::Asked(plan) => plan,
                other => panic!("a question: {other:?}"),
            },
            other => panic!("a question: {other:?}"),
        }
    }

    async fn answer(&self, question: u64, accept: bool) -> Result<KeySetupOutcome, EngineError> {
        let command = Command::KeySetupAnswer { question, accept };
        match self.bench.engine.dispatch(command).await? {
            Outcome::KeySetup(outcome) => Ok(*outcome),
            other => panic!("how it ended: {other:?}"),
        }
    }

    async fn yes(&self, plan: &KeySetupPlan) -> KeySetupReport {
        match self.answer(plan.question, true).await.expect("done") {
            KeySetupOutcome::Done(report) => report,
            other => panic!("a report: {other:?}"),
        }
    }

    async fn stored(&self) -> Connection {
        self.bench.db.connection(self.id).await.expect("there")
    }

    /// The method a new session of the connection signs in with.
    async fn signs_in_with(&self) -> AuthUsed {
        let engine = &self.bench.engine;
        engine
            .dispatch(Command::DisconnectSession { id: self.id })
            .await
            .expect("closed");
        match engine
            .dispatch(Command::ConnectSession { id: self.id })
            .await
        {
            Ok(Outcome::Session(status)) => status.login.expect("a login"),
            other => panic!("connected: {other:?}"),
        }
    }

    /// The old sign-in, untouched: the method and the stored password.
    async fn is_as_before(&self) {
        let stored = self.stored().await;
        assert_eq!(stored.auth_method, AuthMethod::Password);
        assert!(stored.secrets.has_password);
        assert_eq!(self.signs_in_with().await, AuthUsed::Password);
    }
}

fn mode(path: &std::path::Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("mode");
}

#[tokio::test]
async fn a_yes_sets_the_key_up_and_the_password_stays_stored() {
    let server = Server::start(true).await;
    let mut events = server.bench.engine.subscribe();
    let plan = server.ask().await;
    assert_eq!(
        (plan.name.as_str(), plan.user.as_str(), plan.host.as_str()),
        ("box", "tester", "127.0.0.1")
    );
    assert_eq!((plan.port, plan.hops.len()), (server.server.port, 0));
    assert!(plan.new_key);
    assert_eq!(plan.step, KeySetupStep::Append);
    assert!(plan.line.starts_with("ssh-ed25519 "), "{}", plan.line);
    assert!(plan.line.contains(" rCommander 20"), "{}", plan.line);
    assert!(server.stored().await.key.is_none(), "nothing stored yet");
    assert!(!server.folder().exists(), "nothing written yet");

    let report = server.yes(&plan).await;
    assert_eq!(report.line, plan.line);
    assert_eq!(report.state, KeyLineState::Added);
    assert_eq!(report.sign_in, KeySignIn::Works);
    assert_eq!(server.content(), format!("{}\n", plan.line));
    let stored = server.stored().await;
    assert_eq!(stored.auth_method, AuthMethod::Key);
    assert!(stored.secrets.has_password, "the password stays");
    let fingerprint = stored.key.expect("a key").fingerprint;
    assert_eq!(
        server.signs_in_with().await,
        AuthUsed::Key {
            fingerprint,
            certificate: None
        }
    );
    // Nothing but the vault holds the private key.
    let mut said = format!("{plan:?}{report:?}");
    while let Ok(event) = events.try_recv() {
        said.push_str(&format!("{event:?}"));
    }
    assert!(!said.contains("PRIVATE KEY"), "{said}");
    assert_eq!(server.bench.engine.scrub_secrets(&said), None);
}

#[tokio::test]
async fn a_no_changes_nothing_and_ends_the_question() {
    let server = Server::start(true).await;
    let plan = server.ask().await;
    let dropped = server.answer(plan.question, false).await.expect("dropped");
    assert_eq!(dropped, KeySetupOutcome::Dropped);
    let late = server.answer(plan.question, true).await;
    assert_eq!(late.expect_err("gone").code(), "key_setup_stale");
    assert!(server.stored().await.key.is_none());
    assert!(!server.folder().exists());
    server.is_as_before().await;
}

#[tokio::test]
async fn a_second_question_takes_the_place_of_the_first() {
    let server = Server::start(true).await;
    let first = server.ask().await;
    let second = server.ask().await;
    assert_ne!(first.line, second.line, "a key of its own");
    let late = server.answer(first.question, true).await;
    assert_eq!(late.expect_err("gone").code(), "key_setup_stale");
    assert_eq!(server.yes(&second).await.sign_in, KeySignIn::Works);
}

#[tokio::test]
async fn a_server_that_does_not_take_the_key_leaves_the_old_sign_in() {
    let server = Server::start(false).await;
    let plan = server.ask().await;
    let report = server.yes(&plan).await;
    assert_eq!(report.state, KeyLineState::Added);
    assert_eq!(
        report.sign_in,
        KeySignIn::Failed("ssh_auth_failed".to_owned())
    );
    server.is_as_before().await;
    // Again: the stored key, its line found, no second one.
    let again = server.ask().await;
    assert!(!again.new_key);
    assert_eq!(again.step, KeySetupStep::Present);
    assert_eq!(server.yes(&again).await.state, KeyLineState::Present);
    assert_eq!(server.content(), format!("{}\n", plan.line));
    assert_eq!(server.faults.writes(), 1);
}

#[tokio::test]
async fn a_write_that_broke_off_leaves_the_old_sign_in_and_is_finished_by_the_next() {
    let server = Server::start(true).await;
    let plan = server.ask().await;
    server.faults.lose_next_write_after(30);
    let report = server.yes(&plan).await;
    assert_eq!(report.state, KeyLineState::Unknown);
    assert!(matches!(report.sign_in, KeySignIn::Failed(_)), "{report:?}");
    server.is_as_before().await;

    let again = server.ask().await;
    assert!(!again.new_key, "the key of the first attempt");
    assert_eq!(again.step, KeySetupStep::Append);
    let report = server.yes(&again).await;
    assert_eq!(report.state, KeyLineState::Added);
    assert_eq!(report.sign_in, KeySignIn::Works);
    assert_eq!(
        server.content(),
        format!("{}\n{}\n", &plan.line[..30], plan.line)
    );
}

#[tokio::test]
async fn a_line_that_arrived_without_its_answer_is_proved_by_the_sign_in() {
    let server = Server::start(true).await;
    let plan = server.ask().await;
    server.faults.lose_next_write_after(usize::MAX);
    let report = server.yes(&plan).await;
    assert_eq!(report.state, KeyLineState::Unknown);
    assert_eq!(report.sign_in, KeySignIn::Works);
    assert_eq!(server.stored().await.auth_method, AuthMethod::Key);
}

#[tokio::test]
async fn a_refused_write_tries_no_sign_in() {
    let server = Server::start(true).await;
    let plan = server.ask().await;
    server.faults.refuse_next_write_after(0);
    let report = server.yes(&plan).await;
    assert_eq!(report.state, KeyLineState::Refused);
    assert_eq!(report.sign_in, KeySignIn::NotTried);
    server.is_as_before().await;
}

#[tokio::test]
async fn a_line_for_the_hand_is_tried_once_the_person_entered_it() {
    let server = Server::start(true).await;
    fs::create_dir(server.folder()).expect("folder");
    mode(&server.folder(), 0o770);
    let stop = KeyStop {
        place: KeyPlace::Folder,
        trouble: KeyTrouble::OpenToOthers,
    };
    let plan = server.ask().await;
    assert_eq!(plan.step, KeySetupStep::ByHand(stop));
    let report = server.yes(&plan).await;
    assert_eq!(report.state, KeyLineState::ByHand(stop));
    assert!(matches!(report.sign_in, KeySignIn::Failed(_)), "{report:?}");
    server.is_as_before().await;

    let again = server.ask().await;
    fs::write(server.file(), format!("{}\n", again.line)).expect("by hand");
    assert_eq!(server.yes(&again).await.sign_in, KeySignIn::Works);
    assert_eq!(server.faults.writes(), 0, "rCommander wrote nothing");
}

#[tokio::test]
async fn a_folder_opened_to_others_after_the_question_stops_the_write() {
    let server = Server::start(true).await;
    fs::create_dir(server.folder()).expect("folder");
    mode(&server.folder(), 0o700);
    let plan = server.ask().await;
    assert_eq!(plan.step, KeySetupStep::Append);
    mode(&server.folder(), 0o777);
    let report = server.yes(&plan).await;
    assert!(
        matches!(report.state, KeyLineState::ByHand(_)),
        "{report:?}"
    );
    assert_eq!(report.sign_in, KeySignIn::NotTried);
    assert_eq!(server.faults.writes(), 0);
    server.is_as_before().await;
}

#[tokio::test]
async fn a_connection_changed_after_the_question_ends_it() {
    let server = Server::start(true).await;
    for patch in [
        ConnectionPatch {
            username: Some("root".to_owned()),
            ..ConnectionPatch::default()
        },
        ConnectionPatch {
            host: Some("localhost".to_owned()),
            ..ConnectionPatch::default()
        },
    ] {
        let plan = server.ask().await;
        super::patched(&server.bench, server.id, patch).await;
        let refused = server.answer(plan.question, true).await;
        assert_eq!(refused.expect_err("changed").code(), "key_setup_stale");
        assert!(server.stored().await.key.is_none(), "no key stored");
        assert!(!server.folder().exists(), "nothing written");
        let back = ConnectionPatch {
            username: Some("tester".to_owned()),
            host: Some("127.0.0.1".to_owned()),
            ..ConnectionPatch::default()
        };
        super::patched(&server.bench, server.id, back).await;
    }
}

#[tokio::test]
async fn a_locked_vault_keeps_the_question_for_after_the_unlock() {
    let server = Server::start(true).await;
    let plan = server.ask().await;
    let engine = &server.bench.engine;
    engine.dispatch(Command::LockVault).await.expect("locked");
    let locked = server.answer(plan.question, true).await;
    assert_eq!(locked.expect_err("locked").code(), "vault_locked");
    assert!(!server.folder().exists(), "nothing written");
    engine
        .dispatch(Command::UnlockVault {
            password: SecretParam::from("correct horse battery"),
        })
        .await
        .expect("unlocked");
    assert_eq!(server.yes(&plan).await.sign_in, KeySignIn::Works);
}

#[tokio::test]
async fn a_stored_key_is_used_and_never_replaced() {
    let server = Server::start(true).await;
    server
        .bench
        .engine
        .store_private_key(server.id, SecretString::from(CLIENT_ED25519), None, None)
        .await
        .expect("a key of its own");
    let before = server.stored().await.key.expect("a key");
    let plan = server.ask().await;
    assert!(!plan.new_key);
    assert!(
        plan.line
            .starts_with(&format!("{} rCommander ", before.public_key)),
        "{}",
        plan.line
    );
    assert_eq!(server.yes(&plan).await.sign_in, KeySignIn::Works);
    assert_eq!(server.stored().await.key, Some(before));
}

/// A key stored after the question is another key than the one shown.
#[tokio::test]
async fn a_key_stored_after_the_question_is_not_overwritten() {
    let server = Server::start(true).await;
    let plan = server.ask().await;
    server
        .bench
        .engine
        .store_private_key(server.id, SecretString::from(CLIENT_ED25519), None, None)
        .await
        .expect("a key of its own");
    let before = server.stored().await.key;
    let refused = server.answer(plan.question, true).await;
    assert_eq!(refused.expect_err("changed").code(), "key_setup_stale");
    assert_eq!(server.stored().await.key, before);
    assert!(!server.folder().exists());
}

#[tokio::test]
async fn a_login_order_without_keys_gets_the_key_first() {
    let server = Server::start(true).await;
    let prefs = SessionPrefs {
        auth_order: vec![AuthKind::Password],
        ..SessionPrefs::default()
    };
    server
        .bench
        .engine
        .dispatch(Command::SetSessionPrefs {
            id: server.id,
            prefs,
        })
        .await
        .expect("stored");
    let plan = server.ask().await;
    assert_eq!(server.yes(&plan).await.sign_in, KeySignIn::Works);
    let prefs = server.bench.engine.session_prefs(server.id).await;
    assert_eq!(
        prefs.expect("settings").auth_order,
        [AuthKind::Key, AuthKind::Password]
    );
    assert!(matches!(server.signs_in_with().await, AuthUsed::Key { .. }));
}

/// The jump host signs in as ever, with its password; only the server behind it gets the key.
#[tokio::test]
async fn the_way_through_a_jump_host_is_shown_and_taken() {
    let server = Server::start(true).await;
    let gate = Bench::server(true).await;
    let hop = server.bench.connection("gate", gate.port, None, true).await;
    let behind = ConnectionPatch {
        jump_id: Some(hop.0),
        ..ConnectionPatch::default()
    };
    super::patched(&server.bench, server.id, behind).await;
    let plan = server.ask().await;
    assert_eq!(plan.hops, ["gate"]);
    assert_eq!(server.yes(&plan).await.sign_in, KeySignIn::Works);
    let gate = server.bench.db.connection(hop).await.expect("there");
    assert_eq!(gate.auth_method, AuthMethod::Password);
    assert!(gate.key.is_none());
}

/// The new key is known to the mask before anything can say it.
#[tokio::test]
async fn the_new_key_is_masked_from_the_question_on() {
    let server = Server::start(true).await;
    let plan = server.ask().await;
    let asked = server
        .bench
        .engine
        .inner
        .sessions
        .key_setup
        .take(plan.question)
        .expect("the question");
    let key = asked.new_key.expect("a new key");
    let line = key.expose_secret().lines().nth(1).expect("a line of it");
    assert!(server.bench.engine.scrub_secrets(line).is_some());
    assert!(!plan.line.contains(line));
}
