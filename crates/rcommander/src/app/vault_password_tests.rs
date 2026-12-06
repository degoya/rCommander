//! Changing the master password through `apply` (RC-080-68): offered only while one is set, a
//! mismatch or a short new password refused in the dialog, a wrong current password refused by
//! the engine, and a change done with its note - and no typed password in a log line or in
//! `Debug`.

use std::{
    fmt::Write as _,
    sync::{Arc, Mutex},
};

use rc_db::Db;
use rc_engine::{Command, Outcome, SecretParam, VaultStateKind};
use rc_vault::SecretString;
use tempfile::TempDir;
use tracing_subscriber::layer::SubscriberExt as _;

use super::{Phase, VaultPasswordMsg, Which};
use crate::{
    app::{Message, harness::Harness, palette::VAULT_PASSWORD},
    i18n::{error_text, t},
    recover::LockOrRecover as _,
};

const OLD: &str = "old-master-canary-1";
const NEW: &str = "new-master-canary-2";
const WRONG: &str = "wrong-master-canary-3";

/// Every log line, at every level, with its fields.
#[derive(Clone, Default)]
struct Lines(Arc<Mutex<Vec<String>>>);

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Lines {
    fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        let mut line = String::new();
        event.record(
            &mut |field: &tracing::field::Field, value: &dyn std::fmt::Debug| {
                let _ = write!(line, "{}={value:?} ", field.name());
            },
        );
        self.0
            .lock_or_recover("vault_password_tests.lines")
            .push(line);
    }
}

impl Lines {
    fn all(&self) -> String {
        self.0
            .lock_or_recover("vault_password_tests.lines")
            .join("\n")
    }
}

async fn harness() -> (TempDir, Harness, Db) {
    let root = tempfile::tempdir().expect("temp dir");
    let db = Db::open_in_memory().await.expect("db");
    let harness = Harness::on_db(root.path(), db.clone()).await;
    (root, harness, db)
}

/// The vault gets its master password `OLD`.
async fn create_vault(harness: &Harness) {
    let command = Command::CreateVault {
        password: SecretParam::from(OLD),
    };
    harness.app.engine().dispatch(command).await.expect("vault");
}

async fn send(harness: &mut Harness, message: VaultPasswordMsg) {
    harness.send(Message::VaultPassword(message)).await;
}

/// The three fields typed.
async fn type_in(harness: &mut Harness, current: &str, new: &str, repeat: &str) {
    for (which, typed) in [
        (Which::Current, current),
        (Which::New, new),
        (Which::Repeat, repeat),
    ] {
        send(
            harness,
            VaultPasswordMsg::Input(which, SecretString::from(typed)),
        )
        .await;
    }
}

/// Whether the vault, locked first, opens with `password`.
async fn opens_with(harness: &Harness, password: &str) -> bool {
    let engine = harness.app.engine();
    engine.dispatch(Command::LockVault).await.expect("lock");
    let command = Command::UnlockVault {
        password: SecretParam::from(password),
    };
    engine.dispatch(command).await.is_ok()
}

fn palette_offers_it(harness: &mut Harness) -> bool {
    let _ = harness.app.open_palette();
    let palette = harness.app.palette.take().expect("the palette");
    palette
        .shown
        .iter()
        .filter_map(|index| palette.entry(*index))
        .any(|entry| entry.name == VAULT_PASSWORD)
}

#[tokio::test]
async fn it_is_offered_only_while_a_master_password_is_set() {
    let (_root, mut harness, db) = harness().await;
    send(&mut harness, VaultPasswordMsg::Open).await;
    assert!(harness.app.vault_password.is_none(), "no vault, no dialog");
    assert!(!palette_offers_it(&mut harness));
    let loaded = crate::app::settings::load(harness.app.engine().clone(), db.clone()).await;
    assert!(
        !loaded.expect("loaded").vault,
        "the Vault page offers nothing"
    );

    create_vault(&harness).await;
    assert!(palette_offers_it(&mut harness));
    let loaded = crate::app::settings::load(harness.app.engine().clone(), db).await;
    assert!(
        loaded.expect("loaded").vault,
        "the Vault page offers the change"
    );
    send(&mut harness, VaultPasswordMsg::Open).await;
    let dialog = harness.app.vault_password.as_ref().expect("the dialog");
    assert_eq!(dialog.phase, Phase::Editing);
    assert_eq!(dialog.problem, None);

    // A locked vault is changed too: its current password is asked anyway.
    harness
        .app
        .engine()
        .dispatch(Command::LockVault)
        .await
        .expect("lock");
    harness.press("Escape").await;
    assert!(harness.app.vault_password.is_none(), "Escape closes it");
    send(&mut harness, VaultPasswordMsg::Open).await;
    assert!(
        harness.app.vault_password.is_some(),
        "a locked vault has one"
    );
}

#[tokio::test]
async fn a_mismatch_or_a_short_new_password_is_refused_in_the_dialog() {
    let (_root, mut harness, _db) = harness().await;
    create_vault(&harness).await;
    send(&mut harness, VaultPasswordMsg::Open).await;

    type_in(&mut harness, OLD, NEW, "new-master-canary-9").await;
    harness.press("Enter").await;
    let dialog = harness.app.vault_password.as_ref().expect("the dialog");
    assert_eq!(dialog.phase, Phase::Editing, "nothing was sent");
    assert_eq!(
        dialog.problem.as_deref(),
        Some(t!("vault_password.mismatch"))
    );

    // The engine's minimum, in the engine's words.
    type_in(&mut harness, OLD, "short", "short").await;
    send(&mut harness, VaultPasswordMsg::Submit).await;
    let dialog = harness.app.vault_password.as_ref().expect("the dialog");
    assert_eq!(dialog.phase, Phase::Editing);
    assert_eq!(
        dialog.problem,
        Some(error_text("master_password_too_short"))
    );

    type_in(&mut harness, "", NEW, NEW).await;
    send(&mut harness, VaultPasswordMsg::Submit).await;
    let dialog = harness.app.vault_password.as_ref().expect("the dialog");
    assert_eq!(
        dialog.problem.as_deref(),
        Some(t!("vault_password.current_empty"))
    );
    // Typing again clears the problem; the old password still opens the vault.
    type_in(&mut harness, OLD, NEW, NEW).await;
    let dialog = harness.app.vault_password.as_ref().expect("the dialog");
    assert_eq!(dialog.problem, None);
    assert!(opens_with(&harness, OLD).await);
}

#[tokio::test]
async fn a_wrong_current_password_shows_the_engines_refusal() {
    let (_root, mut harness, _db) = harness().await;
    create_vault(&harness).await;
    send(&mut harness, VaultPasswordMsg::Open).await;
    type_in(&mut harness, WRONG, NEW, NEW).await;
    send(&mut harness, VaultPasswordMsg::Submit).await;

    let dialog = harness
        .app
        .vault_password
        .as_ref()
        .expect("the dialog stays");
    assert_eq!(dialog.phase, Phase::Editing);
    assert_eq!(dialog.problem, Some(error_text("vault_wrong_password")));
    assert_eq!(rc_vault::ExposeSecret::expose_secret(&dialog.current), "");
    assert_eq!(rc_vault::ExposeSecret::expose_secret(&dialog.new), NEW);
    assert!(opens_with(&harness, OLD).await, "nothing changed");
    assert!(!opens_with(&harness, NEW).await);
}

#[tokio::test]
async fn a_change_shows_its_note_and_no_password_reaches_a_log_line() {
    let lines = Lines::default();
    let _logs =
        tracing::subscriber::set_default(tracing_subscriber::registry().with(lines.clone()));
    let (_root, mut harness, _db) = harness().await;
    create_vault(&harness).await;
    send(&mut harness, VaultPasswordMsg::Open).await;
    type_in(&mut harness, OLD, NEW, NEW).await;
    let mut shown = format!("{:?}", harness.app.vault_password);
    harness.press("Enter").await;

    let dialog = harness.app.vault_password.as_ref().expect("the note");
    assert_eq!(dialog.phase, Phase::Done);
    assert_eq!(rc_vault::ExposeSecret::expose_secret(&dialog.new), "");
    assert_eq!(
        harness.app.info.as_deref(),
        Some(t!("vault_password.changed"))
    );
    let Ok(Outcome::Vault(status)) = harness.app.engine().dispatch(Command::GetVaultStatus).await
    else {
        panic!("the vault's status");
    };
    assert_eq!(status.state, VaultStateKind::Unlocked);
    assert!(opens_with(&harness, NEW).await);
    assert!(!opens_with(&harness, OLD).await);

    // Enter closes the note.
    harness.press("Enter").await;
    assert!(harness.app.vault_password.is_none());

    let typed = VaultPasswordMsg::Input(Which::New, SecretString::from(NEW));
    let _ = write!(shown, "{typed:?}");
    shown.push_str(&lines.all());
    for canary in [OLD, NEW] {
        assert!(!shown.contains(canary), "{canary} in {shown}");
    }
}
