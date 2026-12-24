//! The page of the secret sources that need an address (RC-130-11): only such a source is
//! offered, another address loses the tick, a value typed is sent once and never shown, Test
//! asks at the saved address alone.

use rc_engine::{
    Command, Outcome, SecretSourcesOutcome, SourceAccess,
    secret_sources::{SecretSourceInfo, SourceAccessInfo},
};
use rc_vault::{SecretString, VaultStateKind, VaultStatus};

use super::{SourceAccessMsg, SourceAccessPage};
use crate::app::{
    Effect,
    connections::{
        ConnectionManager,
        jobs::{ConnJob, Then},
        vault::{AfterVault, Ask},
    },
};

const SOURCE: &str = "plugin:019d0000-0000-7000-8000-0000000000b3";
const LOCAL: &str = "plugin:019d0000-0000-7000-8000-0000000000b1";
const ADDRESS: &str = "https://vault.example.net/";
const TOKEN: &str = "canary-access-8842";

fn info(source: &str, access: Option<SourceAccessInfo>) -> SecretSourceInfo {
    SecretSourceInfo {
        source: source.to_owned(),
        name: "A vault".to_owned(),
        state: "failed".to_owned(),
        code: None,
        lends: true,
        access,
    }
}

fn manager() -> ConnectionManager {
    let mut manager = ConnectionManager::default();
    let access = SourceAccessInfo {
        has_address: false,
        approved: false,
    };
    manager.sources.sources = vec![info(LOCAL, None), info(SOURCE, Some(access))];
    manager
}

fn access(address: Option<&str>, approved: bool) -> SourceAccess {
    SourceAccess {
        source: SOURCE.to_owned(),
        name: "A vault".to_owned(),
        plugin_key: "the key shown".to_owned(),
        address: address.map(str::to_owned),
        approved,
        slots: vec!["token".to_owned()],
        stored: Vec::new(),
    }
}

fn answer(outcome: SecretSourcesOutcome) -> SourceAccessMsg {
    SourceAccessMsg::Answer(Box::new(Ok(Outcome::SecretSources(Box::new(outcome)))))
}

/// The page, filled with what the engine keeps.
fn open(address: Option<&str>, approved: bool) -> ConnectionManager {
    let mut manager = manager();
    let effects = manager.on_source_access(SourceAccessMsg::Open);
    assert!(matches!(
        command(&effects),
        Some(Command::GetSourceAccess { source }) if source == SOURCE
    ));
    manager.on_source_access(answer(SecretSourcesOutcome::Access(access(
        address, approved,
    ))));
    manager
}

/// The page's command of the first effect.
fn command(effects: &[Effect]) -> Option<&Command> {
    match effects.first() {
        Some(Effect::Connections(ConnJob::SourceAccess(command))) => Some(command.as_ref()),
        _ => None,
    }
}

/// Whether the sources are read again.
fn relists(effects: &[Effect]) -> bool {
    matches!(
        effects,
        [Effect::Connections(ConnJob::Run(Then::Sources, _))]
    )
}

fn page(manager: &ConnectionManager) -> &SourceAccessPage {
    manager.source_access.as_ref().expect("the page")
}

#[test]
fn only_a_source_with_an_address_is_offered() {
    let offered: Vec<String> = manager()
        .addressed_sources()
        .map(|info| info.source.clone())
        .collect();
    assert_eq!(offered, [SOURCE]);
    let mut none = ConnectionManager::default();
    none.sources.sources = vec![info(LOCAL, None)];
    assert!(none.on_source_access(SourceAccessMsg::Open).is_empty());
    assert!(none.source_access.is_none());
}

#[test]
fn a_value_is_sent_once_with_its_address_and_approval() {
    let mut manager = open(None, false);
    assert!(!page(&manager).can_save(), "no address");
    manager.on_source_access(SourceAccessMsg::Address(format!(" {ADDRESS} ")));
    manager.on_source_access(SourceAccessMsg::Approve(true));
    manager.on_source_access(SourceAccessMsg::Typed(
        "token".to_owned(),
        SecretString::from(TOKEN),
    ));
    assert!(!format!("{:?}", page(&manager)).contains(TOKEN));
    let effects = manager.on_source_access(SourceAccessMsg::Save);
    let Some(Command::SaveSourceAccess(request)) = command(&effects) else {
        panic!("a save");
    };
    assert_eq!(request.address, ADDRESS);
    assert_eq!(request.plugin_key, "the key shown");
    assert!(request.approved);
    assert_eq!(request.secrets.len(), 1);
    assert!(!format!("{request:?}").contains(TOKEN));
    assert!(
        manager.on_source_access(SourceAccessMsg::Save).is_empty(),
        "one at a time"
    );
    let effects = manager.on_source_access(answer(SecretSourcesOutcome::Access(access(
        Some(ADDRESS),
        true,
    ))));
    assert!(relists(&effects));
    assert_eq!(page(&manager).typed("token"), "", "forgotten once sent");
}

/// The approval was given for an address, not for whatever is typed next.
#[test]
fn another_address_loses_the_tick() {
    let mut manager = open(Some(ADDRESS), true);
    assert!(page(&manager).approved);
    manager.on_source_access(SourceAccessMsg::Address(
        "https://other.example/".to_owned(),
    ));
    assert!(!page(&manager).approved);
    assert!(!page(&manager).can_test());
    manager.on_source_access(SourceAccessMsg::Address(ADDRESS.to_owned()));
    assert!(page(&manager).approved, "the approved one again");
}

#[test]
fn the_saved_access_alone_is_tested() {
    let mut manager = open(Some(ADDRESS), true);
    manager.on_source_access(SourceAccessMsg::Typed(
        "token".to_owned(),
        SecretString::from(TOKEN),
    ));
    assert!(manager.on_source_access(SourceAccessMsg::Test).is_empty());
    manager.on_source_access(SourceAccessMsg::Typed(
        "token".to_owned(),
        SecretString::from(""),
    ));
    let effects = manager.on_source_access(SourceAccessMsg::Test);
    assert!(matches!(
        command(&effects),
        Some(Command::TestSecretSource { source }) if source == SOURCE
    ));
    let effects = manager.on_source_access(answer(SecretSourcesOutcome::Tested {
        source: SOURCE.to_owned(),
        state: "ready".to_owned(),
    }));
    assert!(relists(&effects));
    assert_eq!(page(&manager).tested.as_deref(), Some("ready"));
}

#[test]
fn a_refusal_keeps_what_was_typed_and_escape_leaves() {
    let mut manager = open(None, false);
    manager.on_source_access(SourceAccessMsg::Address("http://vault.example/".to_owned()));
    manager.on_source_access(SourceAccessMsg::Save);
    manager.on_source_access(SourceAccessMsg::Answer(Box::new(Err(
        "secret_source_address_invalid",
    ))));
    assert!(page(&manager).error.is_some());
    assert_eq!(page(&manager).address, "http://vault.example/");
    assert!(page(&manager).can_save(), "corrected and sent again");
    let escape: rc_engine::Chord = "Escape".parse().expect("a chord");
    manager.source_access_key(&escape, false);
    assert!(manager.source_access.is_none());
}

#[test]
fn an_access_is_removed_while_one_is_stored() {
    let mut manager = open(None, false);
    assert!(manager.on_source_access(SourceAccessMsg::Remove).is_empty());
    let mut manager = open(Some(ADDRESS), true);
    let effects = manager.on_source_access(SourceAccessMsg::Remove);
    assert!(matches!(
        command(&effects),
        Some(Command::DeleteSourceAccess { source }) if source == SOURCE
    ));
}

/// RC-130-38: a vault that is locked or not made yet asks for the master password; what is typed
/// stays and is saved once the vault is open.
#[test]
fn a_locked_vault_is_unlocked_and_the_page_saved_again() {
    for (code, asked) in [("vault_locked", Ask::Unlock), ("vault_absent", Ask::Create)] {
        let mut manager = open(None, false);
        manager.on_source_access(SourceAccessMsg::Address(ADDRESS.to_owned()));
        manager.on_source_access(SourceAccessMsg::Typed(
            "token".to_owned(),
            SecretString::from(TOKEN),
        ));
        manager.on_source_access(SourceAccessMsg::Save);
        manager.on_source_access(SourceAccessMsg::Answer(Box::new(Err(code))));
        let prompt = manager.prompt.as_ref().expect("the vault's question");
        assert_eq!(prompt.ask, asked);
        assert_eq!(prompt.after, AfterVault::SourceAccess);
        assert!(page(&manager).error.is_none(), "a question, no error");

        let effects = manager.vault_opened(Ok(Outcome::Vault(VaultStatus {
            state: VaultStateKind::Unlocked,
            ..VaultStatus::absent()
        })));
        assert!(manager.prompt.is_none());
        let Some(Command::SaveSourceAccess(request)) = command(&effects) else {
            panic!("saved again");
        };
        assert_eq!(request.address, ADDRESS);
        assert_eq!(request.secrets.len(), 1, "the typed value goes with it");
    }
}

/// Any other command the vault refuses keeps its error: nothing typed waits for the unlock.
#[test]
fn a_test_the_vault_refuses_shows_why() {
    let mut manager = open(Some(ADDRESS), true);
    manager.on_source_access(SourceAccessMsg::Test);
    manager.on_source_access(SourceAccessMsg::Answer(Box::new(Err("vault_locked"))));
    assert!(manager.prompt.is_none());
    assert!(page(&manager).error.is_some());
}
