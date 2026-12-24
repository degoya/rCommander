//! A secret source at an address the person entered (RC-130-11), over an installed test source:
//! nothing is reached before the address is approved; its access lies in the vault and reaches
//! its server alone; MCP learns that an address is there and approves none. The accounts such a
//! source lends are in `secret_sources_account_tests.rs`.

use rc_plugin_host::{public_key_base64, test_support::signing_key, testbed::secrets::LENT};

use super::{
    test_setup::{ADDRESS, ID, SOURCE, Setup, TOKEN, asking_bed, drain, vault},
    *,
};
use crate::{
    Command, ConnectionKind, EngineEvent, Outcome, SecretParam, inventory::InventorySecret,
};

/// Before a person approved an address the source reaches nothing and says why; afterwards its
/// server gets the access, and nobody else: not the database in clear, no answer, no record.
#[tokio::test]
async fn a_source_is_asked_at_its_approved_address_only() {
    let (address, mut seen) = vault().await;
    let setup = Setup::new(&asking_bed(), "", ConnectionKind::Ssh, 22).await;
    let refused = setup.secret(true).await.expect_err("no address");
    assert_eq!(refused.code(), "secret_source_not_set_up");
    let listed = setup.seen_by_mcp().await;
    assert!(
        listed.contains(r#""access":{"has_address":false,"approved":false}"#),
        "{listed}"
    );

    let entered = setup.save(&address, false, TOKEN).await.expect("stored");
    assert!(!entered.approved);
    assert_eq!(entered.slots, ["token", "pin"]);
    assert_eq!(entered.stored, ["token"]);
    let refused = setup.secret(true).await.expect_err("not approved");
    assert_eq!(refused.code(), "secret_source_not_set_up");
    assert!(seen.try_recv().is_err(), "nothing was asked");

    // The same address approved: the value given before stays.
    let approved = setup.save(&address, true, "").await.expect("approved");
    assert!(approved.approved);
    assert_eq!(approved.stored, ["token"]);
    assert_eq!(setup.secret(true).await.expect("asked"), "from-the-vault");
    let request = seen.recv().await.expect("a request");
    assert!(request.contains(&format!("Bearer {TOKEN}")), "{request}");

    let listed = setup.seen_by_mcp().await;
    assert!(
        listed.contains(r#""access":{"has_address":true,"approved":true}"#),
        "{listed}"
    );
    assert!(!listed.contains(&address), "{listed}");
    assert!(!setup.stored(TOKEN), "in clear in the database");
    let records = format!(
        "{:?}",
        setup
            .engine
            .plugin_execution_log()
            .expect("a log")
            .records(ID)
    );
    for text in [&listed, &format!("{approved:?}"), &records] {
        assert!(!text.contains(TOKEN), "{text}");
    }
    let scrubbed = setup.engine.scrub_secrets(&format!("x {TOKEN}"));
    assert!(!scrubbed.expect("known").contains(TOKEN));
}

/// Another address takes neither the approval nor the values along.
#[tokio::test]
async fn a_changed_address_needs_both_again() {
    let (address, mut seen) = vault().await;
    let setup = Setup::new(&asking_bed(), "", ConnectionKind::Ssh, 22).await;
    setup.save(ADDRESS, true, TOKEN).await.expect("approved");
    let moved = setup.save(&address, false, "").await.expect("moved");
    assert!(!moved.approved);
    assert!(moved.stored.is_empty());
    setup.save(&address, true, "").await.expect("approved");
    assert!(
        setup.secret(true).await.is_err(),
        "the value was not given for this address"
    );
    assert!(seen.try_recv().is_err(), "nothing was asked");

    let source = SOURCE.to_owned();
    setup
        .engine
        .dispatch(Command::DeleteSourceAccess { source })
        .await
        .expect("removed");
    assert_eq!(setup.access().await.address, None);
    let refused = setup.secret(true).await.expect_err("no address");
    assert_eq!(refused.code(), "secret_source_not_set_up");
}

/// A package signed by another key is another plugin: the approval was not given to it.
#[tokio::test]
async fn an_approval_belongs_to_the_signing_key() {
    let setup = Setup::new(&asking_bed(), "", ConnectionKind::Ssh, 22).await;
    setup
        .db
        .save_secret_source_access(ID, "YW5vdGhlci1rZXk=", ADDRESS, true)
        .await
        .expect("another author's");
    let read = setup.access().await;
    assert_eq!(read.address.as_deref(), Some(ADDRESS));
    assert!(!read.approved);
    let refused = setup.secret(true).await.expect_err("not approved");
    assert_eq!(refused.code(), "secret_source_not_set_up");
}

/// What is saved is for the plugin the person saw: one signed by another key by now gets nothing
/// (RC-130-30).
#[tokio::test]
async fn a_source_signed_by_another_key_than_shown_is_refused() {
    let setup = Setup::new(&asking_bed(), "", ConnectionKind::Ssh, 22).await;
    let shown = setup.access().await;
    assert_eq!(shown.plugin_key, public_key_base64(&signing_key(9)));
    let refused = setup
        .engine
        .dispatch(Command::SaveSourceAccess(SourceAccessRequest {
            source: SOURCE.to_owned(),
            plugin_key: public_key_base64(&signing_key(8)),
            address: ADDRESS.to_owned(),
            approved: true,
            secrets: vec![InventorySecret {
                slot: "token".to_owned(),
                value: SecretParam::from(TOKEN),
            }],
        }))
        .await;
    assert_eq!(
        refused.expect_err("another key").code(),
        "secret_source_other_key"
    );
    assert_eq!(setup.access().await, shown);
}

/// Everything here is a person's: an agent sets nothing up, changes nothing and tests nothing.
#[tokio::test]
async fn an_agent_sets_up_no_source() {
    let setup = Setup::new(&asking_bed(), "", ConnectionKind::Ssh, 22).await;
    let source = SOURCE.to_owned();
    for command in [
        Command::GetSourceAccess {
            source: source.clone(),
        },
        Command::DeleteSourceAccess {
            source: source.clone(),
        },
        Command::SaveSourceAccess(SourceAccessRequest {
            source: source.clone(),
            plugin_key: public_key_base64(&signing_key(9)),
            address: ADDRESS.to_owned(),
            approved: true,
            secrets: Vec::new(),
        }),
        Command::TestSecretSource { source },
    ] {
        let refused = setup.engine.dispatch_mcp(command).await;
        assert_eq!(refused.expect_err("GUI only").code(), "gui_only");
    }
    assert_eq!(setup.access().await.address, None);
}

/// A refused address or an unknown field changes nothing; the same for a locked vault, which
/// would leave an approved address without its access.
#[tokio::test]
async fn a_refused_change_leaves_the_access_as_it_was() {
    let setup = Setup::new(&asking_bed(), "", ConnectionKind::Ssh, 22).await;
    setup.save(ADDRESS, true, TOKEN).await.expect("approved");
    let before = setup.access().await;
    let refused = setup.save("http://vault.example.net/", true, TOKEN).await;
    assert_eq!(
        refused.expect_err("in clear").code(),
        "secret_source_address_invalid"
    );
    let unknown = setup
        .engine
        .dispatch(Command::SaveSourceAccess(SourceAccessRequest {
            source: SOURCE.to_owned(),
            plugin_key: public_key_base64(&signing_key(9)),
            address: "https://vault.example.org/".to_owned(),
            approved: true,
            secrets: vec![InventorySecret {
                slot: "other".to_owned(),
                value: SecretParam::from("x"),
            }],
        }))
        .await;
    assert_eq!(
        unknown.expect_err("no such field").code(),
        "secret_source_invalid"
    );
    setup
        .engine
        .dispatch(Command::LockVault)
        .await
        .expect("locked");
    let locked = setup.save("https://vault.example.org/", true, TOKEN).await;
    assert_eq!(locked.expect_err("locked").code(), "vault_locked");
    assert_eq!(setup.access().await, before);
}

/// The access lies in the vault: a locked one asks the person to unlock it, never for an agent.
#[tokio::test]
async fn a_locked_vault_is_asked_for_in_the_window() {
    let setup = Setup::lending(LENT, ConnectionKind::Ssh, 22).await;
    setup
        .engine
        .dispatch(Command::LockVault)
        .await
        .expect("locked");
    let mut events = setup.engine.subscribe();
    let agent = setup.secret(false).await.expect_err("locked");
    assert_eq!(agent.code(), "vault_locked");
    let asked = |events: &[EngineEvent]| {
        events
            .iter()
            .any(|event| matches!(event, EngineEvent::SecretNeeded { .. }))
    };
    assert!(!asked(&drain(&mut events)));
    let person = setup.secret(true).await.expect_err("locked");
    assert_eq!(person.code(), "vault_locked");
    assert!(asked(&drain(&mut events)));
    assert_eq!(setup.calls("checkout-for"), 0);
    let listed = setup.seen_by_mcp().await;
    assert!(listed.contains("vault_locked"), "{listed}");
}

/// An agent reads the state from what is stored and searches nothing; the window asks.
#[tokio::test]
async fn an_agent_asks_no_source_at_an_entered_address() {
    let setup = Setup::new(&asking_bed(), "", ConnectionKind::Ssh, 22).await;
    let listed = setup.seen_by_mcp().await;
    assert!(listed.contains("secret_source_not_set_up"), "{listed}");
    setup.save(ADDRESS, true, TOKEN).await.expect("approved");
    let listed = setup.seen_by_mcp().await;
    assert!(listed.contains(r#""state":"not_asked""#), "{listed}");
    let search = Command::SearchSecretSource {
        source: SOURCE.to_owned(),
        query: "db".to_owned(),
    };
    let refused = setup.engine.dispatch_mcp(search.clone()).await;
    assert_eq!(
        refused.expect_err("the person's").code(),
        "secret_source_search_gui_only"
    );
    assert_eq!(setup.calls("status") + setup.calls("search"), 0);
    setup.engine.dispatch(search).await.expect("the window");
    assert_eq!(setup.calls("search"), 1);
}

/// A value is stored without the space around it, so what the server repeats of it is known; one
/// no header can carry is refused before anything changes.
#[tokio::test]
async fn a_value_is_trimmed_and_checked() {
    let (address, mut seen) = vault().await;
    let setup = Setup::new(&asking_bed(), "", ConnectionKind::Ssh, 22).await;
    for value in ["canary\n8842", "canary\r\nX-Other: 1", "canary\u{1b}8842"] {
        let refused = setup.save(&address, true, value).await;
        let refused = refused.expect_err("a control character");
        assert_eq!(refused.code(), "secret_source_value_invalid");
        assert!(!refused.to_string().contains("canary"), "{refused}");
    }
    assert_eq!(setup.access().await.address, None);

    let padded = format!(" \t{TOKEN} \r\n");
    setup.save(&address, true, &padded).await.expect("stored");
    setup.secret(true).await.expect("asked");
    let request = seen.recv().await.expect("a request");
    assert!(
        request.contains(&format!("Bearer {TOKEN}\r\n")),
        "{request}"
    );
    let scrubbed = setup.engine.scrub_secrets(&format!("[{TOKEN}]"));
    assert_eq!(scrubbed.as_deref(), Some("[[redacted]]"));

    // Nothing but space is no value: the one given before stays.
    let kept = setup.save(&address, true, " \n").await.expect("saved");
    assert_eq!(kept.stored, ["token"]);
}

/// What was lent under an access goes back before that access changes.
#[tokio::test]
async fn a_changed_access_gives_the_leases_back_first() {
    let setup = Setup::lending(LENT, ConnectionKind::Ssh, 22).await;
    assert_eq!(setup.secret(true).await.expect("lent"), LENT);
    assert_eq!(setup.held(), 1);
    setup
        .save("https://vault.example.org/", true, TOKEN)
        .await
        .expect("moved");
    assert_eq!(setup.calls("checkin"), 1);
    assert_eq!(setup.held(), 0);
}

/// The test asks the source at its address; without an approved one it asks nothing.
#[tokio::test]
async fn a_source_is_tested_from_the_window() {
    let setup = Setup::new(&asking_bed(), "", ConnectionKind::Ssh, 22).await;
    let test = Command::TestSecretSource {
        source: SOURCE.to_owned(),
    };
    let refused = setup.engine.dispatch(test.clone()).await;
    assert_eq!(
        refused.expect_err("not set up").code(),
        "secret_source_not_set_up"
    );
    setup.save(ADDRESS, true, TOKEN).await.expect("approved");
    let tested = setup.engine.dispatch(test).await.expect("asked");
    let Outcome::SecretSources(outcome) = tested else {
        panic!("a source, got {tested:?}");
    };
    assert_eq!(
        *outcome,
        SecretSourcesOutcome::Tested {
            source: SOURCE.to_owned(),
            state: "ready".to_owned(),
        }
    );
}
