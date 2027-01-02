//! The form of a plugin's connection (RC-130-09): what it sends, what a changed address takes
//! away, and that nothing typed outlives it or stands in a `Debug` output.

use rc_engine::{
    AddressAsk, Command, ConnectionField, ConnectionFieldKind, ConnectionPluginInfo,
    ConnectionSlot, FolderId, Outcome, PluginConnectionForm, PluginConnectionId,
    PluginConnectionInfo, PluginConnectionPlace, PluginConnectionRequest, PluginConnectionsOutcome,
    VaultStateKind,
};
use rc_vault::SecretString;

use super::{Part, PluginConnMsg, PluginForm, kept, state_text};
use crate::{
    app::{
        Effect,
        connections::{
            ConnectionManager, NameFor, Pending, TreeItem, arrange::moved, jobs::ConnJob,
            jobs::Then,
        },
    },
    i18n::t,
};

#[path = "plugin_connection_kind_tests.rs"]
mod kinds;

const PLUGIN: &str = "019d0000-0000-7000-8000-0000000000e1";
const ADDRESS: &str = "https://storage.example.net/";
const CANARY: &str = "canary-secret-7734";

fn field(key: &str, required: bool, default: Option<&str>, choices: &[&str]) -> ConnectionField {
    ConnectionField {
        key: key.into(),
        label: key.to_uppercase(),
        help: None,
        kind: ConnectionFieldKind::Text,
        required,
        default: default.map(str::to_owned),
        choices: choices.iter().map(|one| (*one).to_owned()).collect(),
    }
}

const KEY: &str = "the key shown";

fn plugin() -> ConnectionPluginInfo {
    let slot = |name: &str, required| ConnectionSlot {
        name: name.into(),
        label: name.into(),
        required,
    };
    ConnectionPluginInfo {
        id: PLUGIN.into(),
        name: "Storage".into(),
        version: "1.0.0".into(),
        key: KEY.into(),
        scheme: "store".into(),
        address: AddressAsk { entered: true },
        fields: vec![
            field("region", true, Some("eu-1"), &[]),
            field("bucket", false, None, &[]),
            field("tier", false, Some("hot"), &["hot", "cold"]),
        ],
        slots: vec![slot("access_key", true), slot("token", false)],
    }
}

fn stored(id: i64, name: &str) -> PluginConnectionInfo {
    PluginConnectionInfo {
        id: PluginConnectionId(id),
        folder: None,
        name: name.into(),
        plugin: PLUGIN.into(),
        plugin_name: "Storage".into(),
        location: format!("store://{id}/"),
        ready: true,
        reason: None,
        form: Some(PluginConnectionForm {
            plugin_key: KEY.into(),
            address: ADDRESS.into(),
            fields: [("region".to_owned(), "us-2".to_owned())].into(),
            approved: true,
            stored: vec!["access_key".into(), "token".into()],
        }),
    }
}

fn listed(connections: Vec<PluginConnectionInfo>) -> Result<Outcome, &'static str> {
    Ok(Outcome::PluginConnections(Box::new(
        PluginConnectionsOutcome::Listed {
            connections,
            plugins: vec![plugin()],
        },
    )))
}

fn saved(id: i64) -> Result<Outcome, &'static str> {
    Ok(Outcome::PluginConnections(Box::new(
        PluginConnectionsOutcome::Saved {
            connection: PluginConnectionId(id),
        },
    )))
}

/// A manager with an open vault whose tree has these connections, the cursor on the first.
fn manager(connections: Vec<PluginConnectionInfo>) -> ConnectionManager {
    let mut manager = ConnectionManager {
        vault: Some(VaultStateKind::Unlocked),
        ..ConnectionManager::default()
    };
    manager.plugin_connections_listed(listed(connections));
    manager
}

fn form(manager: &ConnectionManager) -> &PluginForm {
    manager.plugin_form.as_ref().expect("the form is shown")
}

fn say(manager: &mut ConnectionManager, message: PluginConnMsg) {
    manager.on_plugin_connection(message);
}

fn typed(slot: &str, value: &str) -> PluginConnMsg {
    PluginConnMsg::Typed(slot.into(), SecretString::from(value.to_owned()))
}

/// The save the manager sends now, with the form's number.
fn save(manager: &mut ConnectionManager) -> Option<(u32, PluginConnectionRequest)> {
    match manager.save().into_iter().next()? {
        Effect::Connections(ConnJob::Run(Then::PluginSaved(number), command)) => match *command {
            Command::SavePluginConnection(request) => Some((number, request)),
            other => panic!("a save, got {other:?}"),
        },
        _ => None,
    }
}

#[test]
fn a_new_connection_sends_every_field_and_the_typed_secrets() {
    let mut manager = manager(Vec::new());
    say(&mut manager, PluginConnMsg::Kind(Some(PLUGIN.into())));
    // The manifest's defaults stand in the form.
    assert_eq!(form(&manager).fields["region"], "eu-1");
    assert_eq!(form(&manager).fields["tier"], "hot");
    say(&mut manager, PluginConnMsg::Name(" Photos ".into()));
    say(&mut manager, PluginConnMsg::Address(ADDRESS.into()));
    say(
        &mut manager,
        PluginConnMsg::Field("tier".into(), "cold".into()),
    );
    say(&mut manager, PluginConnMsg::Approve(true));
    say(&mut manager, typed("access_key", CANARY));
    say(&mut manager, typed("token", ""));
    let (_, request) = save(&mut manager).expect("a save");
    assert_eq!(request.id, None);
    assert_eq!(request.plugin, PLUGIN);
    assert_eq!(request.plugin_key, KEY);
    assert_eq!(request.name, "Photos");
    assert_eq!(request.address, ADDRESS);
    assert!(request.approve);
    // A line of text, one of the choices; an empty optional field is left out.
    let fields: Vec<_> = request.fields.iter().collect();
    assert_eq!(
        fields,
        [
            (&"region".to_owned(), &"eu-1".to_owned()),
            (&"tier".to_owned(), &"cold".to_owned())
        ]
    );
    let slots: Vec<&str> = request
        .secrets
        .iter()
        .map(|one| one.slot.as_str())
        .collect();
    assert_eq!(slots, ["access_key"], "an empty field is no value");
    assert!(request.clear.is_empty());
}

#[test]
fn what_is_missing_stands_at_its_field_and_nothing_is_sent() {
    let mut manager = manager(Vec::new());
    say(&mut manager, PluginConnMsg::Kind(Some(PLUGIN.into())));
    say(
        &mut manager,
        PluginConnMsg::Field("region".into(), "  ".into()),
    );
    assert!(save(&mut manager).is_none());
    assert!(!manager.busy);
    for part in [Part::Name, Part::Address, Part::Field("region".into())] {
        assert!(form(&manager).error(&part).is_some(), "{part:?}");
    }
    say(&mut manager, PluginConnMsg::Name("Photos".into()));
    assert!(form(&manager).error(&Part::Name).is_none());
    // A refusal of the engine stands there too.
    manager.save_failed("name_taken");
    assert!(form(&manager).error(&Part::Name).is_some());
    manager.save_failed("plugin_connection_address_invalid");
    assert!(form(&manager).error(&Part::Address).is_some());
    let long = "x".repeat(rc_db::MAX_FIELD_CHARS + 1);
    say(&mut manager, PluginConnMsg::Field("bucket".into(), long));
    manager.save_failed("plugin_connection_field_invalid");
    assert!(
        form(&manager)
            .error(&Part::Field("bucket".into()))
            .is_some()
    );
}

#[test]
fn an_untouched_secret_stays_and_clear_takes_one_away() {
    let mut manager = manager(vec![stored(4, "Photos")]);
    let (_, request) = save(&mut manager).expect("a save");
    assert_eq!(request.id, Some(PluginConnectionId(4)));
    assert!(request.approve);
    assert!(request.secrets.is_empty() && request.clear.is_empty());
    manager.busy = false;

    say(&mut manager, PluginConnMsg::Clear("token".into()));
    assert!(form(&manager).has_stored("token") && !form(&manager).keeps("token"));
    let (_, request) = save(&mut manager).expect("a save");
    assert_eq!(request.clear, ["token"]);
    manager.busy = false;

    // Pressed again it stays; typing a new value replaces it instead.
    say(&mut manager, PluginConnMsg::Clear("token".into()));
    assert!(form(&manager).keeps("token"));
    say(&mut manager, PluginConnMsg::Clear("token".into()));
    say(&mut manager, typed("token", CANARY));
    let (_, request) = save(&mut manager).expect("a save");
    assert!(request.clear.is_empty());
    assert_eq!(request.secrets.len(), 1);
}

#[test]
fn another_address_takes_the_approval_and_the_stored_values() {
    let mut manager = manager(vec![stored(4, "Photos")]);
    assert!(form(&manager).approved && !form(&manager).drops());
    say(
        &mut manager,
        PluginConnMsg::Address("https://other.example.net/".into()),
    );
    let shown = form(&manager);
    assert!(!shown.approved && shown.drops());
    assert!(!shown.has_stored("access_key"));
    let (_, request) = save(&mut manager).expect("a save");
    assert!(!request.approve);
    manager.busy = false;
    // The stored address typed again is the approved one.
    say(&mut manager, PluginConnMsg::Address(ADDRESS.into()));
    assert!(form(&manager).approved && form(&manager).keeps("access_key"));
    // Without an address there is nothing to approve.
    say(&mut manager, PluginConnMsg::Address(String::new()));
    say(&mut manager, PluginConnMsg::Approve(true));
    assert!(!form(&manager).approved);
}

/// The plugin was updated with another key while the form had edits: the tick given to the old one
/// is not sent for the new one.
#[test]
fn an_approval_taken_back_meanwhile_leaves_an_edited_form() {
    let mut manager = manager(vec![stored(4, "Photos")]);
    say(&mut manager, PluginConnMsg::Name("Pictures".into()));
    let mut changed = stored(4, "Photos");
    changed.ready = false;
    changed.reason = Some("plugin_key_changed".into());
    let entered = changed.form.as_mut().expect("a form");
    entered.approved = false;
    entered.stored.clear();
    manager.plugin_connections_listed(listed(vec![changed.clone()]));
    assert_eq!(form(&manager).name, "Pictures", "the edit stays");
    assert!(!form(&manager).approved);
    assert!(
        kept(&changed).is_none(),
        "no rename or move hands it to the other plugin"
    );
    assert_eq!(
        state_text(&changed),
        t!("plugin_connection.state.key_changed")
    );
}

/// Another name or folder says nothing of the address or the approval, so an old list brings back
/// neither (RC-130-30).
#[test]
fn a_rename_and_a_move_send_the_place_alone() {
    let mut manager = manager(vec![stored(4, "Photos")]);
    let id = PluginConnectionId(4);
    manager.pending = Some(Pending::Name {
        target: NameFor::Rename(TreeItem::Plugin(id)),
        text: "Pictures".into(),
    });
    let place = |name: &str, folder| {
        Command::PlacePluginConnection(PluginConnectionPlace {
            connection: id,
            name: name.into(),
            folder,
        })
    };
    let effects = manager.submit_name();
    let Some(Effect::Connections(ConnJob::Run(Then::Named(_), command))) = effects.first() else {
        panic!("a rename");
    };
    assert_eq!(**command, place("Pictures", None));
    let into = Some(FolderId(7));
    let moved = moved(&manager.tree, TreeItem::Plugin(id), into, None);
    assert_eq!(moved, Some(place("Photos", into)));
}

/// A save names the stored form it was filled from, and one refused since that is another by now
/// has the list read again: the edits stay, an approval of the address there was does not.
#[test]
fn a_save_names_what_was_seen_and_a_refused_one_reads_anew() {
    let mut manager = manager(vec![stored(4, "Photos")]);
    say(&mut manager, PluginConnMsg::Name("Pictures".into()));
    let (number, request) = save(&mut manager).expect("a save");
    assert_eq!(request.seen, stored(4, "Photos").form);
    let effects = manager.plugin_connection_saved(number, Err("plugin_connection_changed"));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Connections(ConnJob::Run(Then::PluginConnections, _))
    )));
    let mut elsewhere = stored(4, "Photos");
    let entered = elsewhere.form.as_mut().expect("a form");
    entered.address = "https://other.example.net/".into();
    manager.plugin_connections_listed(listed(vec![elsewhere.clone()]));
    assert_eq!(form(&manager).name, "Pictures");
    assert!(form(&manager).address_changed() && !form(&manager).approved);
    let (_, request) = save(&mut manager).expect("a save");
    assert_eq!(request.seen, elsewhere.form);
}

/// The key goes along with what is saved: the one the form was shown with. A form that learns of another one asks anew.
#[test]
fn a_save_names_the_key_that_was_shown() {
    let mut other = plugin();
    other.key = "another key".into();
    let now = |connections| {
        Ok(Outcome::PluginConnections(Box::new(
            PluginConnectionsOutcome::Listed {
                connections,
                plugins: vec![other.clone()],
            },
        )))
    };
    let mut manager = manager(Vec::new());
    say(&mut manager, PluginConnMsg::Kind(Some(PLUGIN.into())));
    say(&mut manager, PluginConnMsg::Name("Photos".into()));
    say(&mut manager, PluginConnMsg::Address(ADDRESS.into()));
    say(&mut manager, PluginConnMsg::Approve(true));
    manager.plugin_connections_listed(now(Vec::new()));
    assert_eq!(form(&manager).name, "Photos", "the edit stays");
    assert!(!form(&manager).approved, "it was for the other plugin");
    let (_, request) = save(&mut manager).expect("a save");
    assert_eq!(request.plugin_key, "another key");
    assert!(!request.approve);
}

#[test]
fn an_answer_for_a_form_no_longer_shown_changes_no_other() {
    let mut manager = manager(vec![stored(4, "Photos"), stored(5, "Videos")]);
    say(&mut manager, typed("token", CANARY));
    let (number, _) = save(&mut manager).expect("a save");
    manager.tree.cursor = Some(TreeItem::Plugin(PluginConnectionId(5)));
    manager.show(manager.tree.cursor);
    say(&mut manager, PluginConnMsg::Name("Films".into()));
    let effects = manager.plugin_connection_saved(number, saved(4));
    assert_eq!(effects.len(), 1, "the list is read again");
    assert!(!manager.busy);
    assert_eq!(form(&manager).id, Some(PluginConnectionId(5)));
    assert_eq!(form(&manager).name, "Films");
    assert!(form(&manager).dirty);
    // A refusal of it is told, but marks no field here.
    manager.plugin_connection_saved(number, Err("name_taken"));
    assert!(form(&manager).error(&Part::Name).is_none());
    assert!(manager.note.is_some());
}

#[test]
fn typed_secrets_go_with_the_save_and_with_the_form() {
    let mut manager = manager(vec![stored(4, "Photos"), stored(5, "Videos")]);
    say(&mut manager, typed("token", CANARY));
    let (number, _) = save(&mut manager).expect("a save");
    assert_eq!(form(&manager).typed("token"), CANARY);
    manager.plugin_connection_saved(number, saved(4));
    assert_eq!(form(&manager).typed("token"), "", "forgotten once stored");
    assert!(form(&manager).keeps("token"));

    say(&mut manager, typed("token", CANARY));
    manager.show(Some(TreeItem::Plugin(PluginConnectionId(4))));
    assert_eq!(form(&manager).typed("token"), "", "gone with its form");
    say(&mut manager, typed("token", CANARY));
    manager.new_connection();
    assert!(manager.plugin_form.is_none());
}

#[test]
fn no_debug_output_shows_what_was_entered() {
    let mut manager = manager(vec![stored(4, "Photos")]);
    let messages = [
        typed("token", CANARY),
        PluginConnMsg::Address(format!("https://user:{CANARY}@storage.example.net/")),
        PluginConnMsg::Field("bucket".into(), CANARY.into()),
    ];
    for message in messages {
        assert!(!format!("{message:?}").contains(CANARY));
        say(&mut manager, message);
    }
    assert!(!format!("{:?}", form(&manager)).contains(CANARY));
    let (_, request) = save(&mut manager).expect("a save");
    assert!(!format!("{request:?}").contains(CANARY));
}

/// A secret waits for the master password; the save runs once the vault is open.
#[test]
fn a_secret_asks_for_the_vault_first() {
    let mut manager = manager(vec![stored(4, "Photos")]);
    manager.vault = Some(VaultStateKind::Locked);
    say(&mut manager, typed("token", CANARY));
    assert!(save(&mut manager).is_none());
    assert!(manager.prompt.is_some());
    assert!(form(&manager).dirty, "the form waits behind the question");
}

#[test]
fn only_a_ready_connection_opens_and_a_deletion_is_asked() {
    let mut waiting = stored(5, "Videos");
    waiting.ready = false;
    waiting.reason = Some("plugin_not_approved".into());
    let mut manager = manager(vec![stored(4, "Photos"), waiting]);
    assert_eq!(
        manager
            .activate(TreeItem::Plugin(PluginConnectionId(4)))
            .len(),
        1
    );
    assert!(manager.note.is_none());
    assert!(
        manager
            .activate(TreeItem::Plugin(PluginConnectionId(5)))
            .is_empty()
    );
    let (note, error) = manager.note.clone().expect("why not");
    assert!(error && note.contains(t!("plugin_connection.state.not_approved")));

    manager.ask_delete();
    assert!(matches!(
        manager.pending,
        Some(Pending::Delete {
            item: TreeItem::Plugin(PluginConnectionId(4)),
            ..
        })
    ));
    let effects = manager.confirm_delete();
    assert!(matches!(
        effects.first(),
        Some(Effect::Connections(ConnJob::Run(Then::Changed, command)))
            if matches!(**command, Command::DeletePluginConnection {
                connection: PluginConnectionId(4)
            })
    ));
}

/// The engine writes a slash behind the server and small letters; typed without, it is the same.
#[test]
fn the_same_address_written_otherwise_is_no_change() {
    for (typed, same) in [
        ("https://storage.example.net", true),
        (" HTTPS://Storage.example.net/ ", true),
        ("https://storage.example.net/other", false),
        ("https://storage.example.net:8443/", false),
        ("http://storage.example.net/", false),
        ("", false),
    ] {
        assert_eq!(
            super::written(typed) == super::written(ADDRESS),
            same,
            "{typed}"
        );
    }
}
