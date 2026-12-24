//! RC-130-31: a question names what the numbers of its call stand for, and the server a panel's
//! folder and the entries of a delete lie on.

use std::time::Duration;

use rc_db::PluginConnectionDraft;
use rc_engine::{
    BarItem, BarSpec, ButtonAction, Command, CommandKind, CommandRef, ConnectionDraft,
    ConnectionId, McpAnswer, McpQuestion, StartItemDraft, UserCommandDraft, VfsPath,
    button_bars::BarButton, plugins::tree_testing::FakeTree,
};
use serde_json::{Value, json};

use crate::test_support::{Built, Fixture, call, person};

/// The value an agent's answer names for `argument`.
fn named<'a>(asked: &'a Value, argument: &str) -> Option<&'a str> {
    asked["arguments"]
        .as_array()?
        .iter()
        .find(|shown| shown["name"] == argument)?
        .get("value")?
        .as_str()
}

/// The value the window's question shows for `argument`.
fn shown<'a>(question: &'a McpQuestion, argument: &str) -> Option<&'a str> {
    let mut arguments = question.arguments.iter();
    let found = arguments.find(|shown| shown.name == argument)?;
    Some(&found.value)
}

/// The SSH connection `web`, behind the jump host `gate`.
async fn web(built: &Built) -> ConnectionId {
    let gate = ConnectionDraft {
        username: Some("jump".to_owned()),
        ..ConnectionDraft::new("gate", "gate.example")
    };
    let gate = built.db.create_connection(None, &gate).await;
    let web = ConnectionDraft {
        username: Some("deploy".to_owned()),
        jump_id: Some(gate.expect("saved").id),
        ..ConnectionDraft::new("web", "web.example")
    };
    let web = built.db.create_connection(None, &web).await;
    web.expect("saved").id
}

const WEB: &str = "sftp://web (deploy@web.example:22, via jump@gate.example:22)";

#[tokio::test]
async fn a_connection_is_named_with_its_user_address_and_jump_host() {
    let built = Fixture::new().with_codes().build().await;
    let id = web(&built).await.0;
    let agent = built.client().await;
    for (tool, arguments) in [
        (
            "ssh_exec",
            json!({ "connection_id": id, "command": "uptime" }),
        ),
        ("terminal_open", json!({ "connection_id": id })),
        ("connections_delete", json!({ "id": id })),
        (
            "login_scripts_assign",
            json!({ "connection_id": id, "script_id": null }),
        ),
    ] {
        let asked = call(&agent, tool, arguments).await;
        assert_eq!(asked["confirmation_required"], true, "{tool}: {asked}");
        assert_eq!(named(&asked, "remote_host"), Some(WEB), "{tool}: {asked}");
    }
}

#[tokio::test]
async fn the_window_names_the_server_a_command_runs_on() {
    let mut built = Fixture::new().build().await;
    built.context.answer_within(Duration::from_secs(30));
    built.engine.attach_window();
    let id = web(&built).await.0;
    let agent = built.client().await;
    let asked = person(&built.engine, McpAnswer::Deny, async {});
    let exec = json!({ "connection_id": id, "command": "uptime" });
    let denied = call(&agent, "ssh_exec", exec).await;
    assert_eq!(denied["code"], "denied_by_user", "{denied}");
    let question = asked.await.expect("joins");
    assert_eq!(
        shown(&question, "remote_host"),
        Some(WEB),
        "{:?}",
        question.arguments
    );
}

#[tokio::test]
async fn an_entry_to_delete_is_named() {
    let built = Fixture::new().with_codes().build().await;
    let db = &built.db;
    let work = db.create_folder(None, "Work").await.expect("a folder").id;
    let servers = db.create_folder(Some(work), "Servers").await;
    let place = VfsPath::local(built.root.path());
    let location = serde_json::to_string(&place).expect("serializes");
    let entry = db
        .add_hotlist(&rc_db::NewHotlistItem {
            parent_id: None,
            name: "Projects",
            location: Some(&location),
            target: None,
        })
        .await
        .expect("an entry");
    let set = db.create_column_set("Photos", "{}").await.expect("a set");
    let list = db.save_queue("Backup", false, &["{}".to_owned()]).await;
    let agent = built.client().await;
    let credential = json!({ "name": "Deploy key", "username": "deploy" });
    let credential = call(&agent, "credentials_save", credential).await;
    for (tool, arguments, name) in [
        (
            "connections_folder_delete",
            json!({ "id": servers.expect("a folder").id.0 }),
            "Work / Servers",
        ),
        (
            "credentials_delete",
            json!({ "id": credential["id"] }),
            "Deploy key",
        ),
        ("hotlist_delete", json!({ "id": entry.id }), "Projects"),
        ("column_sets_delete", json!({ "id": set.id }), "Photos"),
        (
            "queue_delete_saved",
            json!({ "saved": list.expect("a list").id }),
            "Backup",
        ),
    ] {
        let asked = call(&agent, tool, arguments).await;
        assert_eq!(asked["confirmation_required"], true, "{tool}: {asked}");
        assert_eq!(named(&asked, "item_name"), Some(name), "{tool}: {asked}");
        if tool == "hotlist_delete" {
            let folder = built.root.path().display().to_string();
            assert_eq!(named(&asked, "item_place"), Some(folder.as_str()));
        }
    }
}

fn program(command: &str, params: &str) -> CommandRef {
    CommandRef {
        command: command.to_owned(),
        params: params.to_owned(),
        ..CommandRef::default()
    }
}

#[tokio::test]
async fn a_button_and_a_start_menu_row_name_the_program_they_start() {
    let built = Fixture::new().with_codes().build().await;
    let engine = &built.engine;
    let save = |command: Command| async move {
        let saved = engine.dispatch(command).await.expect("saved");
        let saved = serde_json::to_value(&saved).expect("serializes");
        saved["id"].as_i64().expect("an id")
    };
    save(Command::SaveUserCommand {
        id: None,
        command: UserCommandDraft {
            name: "em_np".to_owned(),
            action: program("notepad.exe", "%P%N"),
            ..UserCommandDraft::default()
        },
    })
    .await;
    let row = save(Command::SaveStartItem {
        id: None,
        parent: None,
        item: StartItemDraft {
            title: "Edit".to_owned(),
            action: Some(CommandRef {
                kind: CommandKind::Own,
                ..program("em_np", "")
            }),
            ..StartItemDraft::default()
        },
    })
    .await;
    let bar = save(Command::SaveButtonBar {
        id: None,
        name: "Tools".to_owned(),
        spec: BarSpec {
            items: vec![BarItem::Button(BarButton {
                action: ButtonAction::Command(program("calc.exe", "/x")),
                icon: None,
                tooltip: "Sums".to_owned(),
            })],
            ..BarSpec::default()
        },
    })
    .await;
    let agent = built.client().await;

    let asked = call(&agent, "start_menu_run", json!({ "id": row })).await;
    assert_eq!(named(&asked, "item_name"), Some("Edit"), "{asked}");
    let runs = "em_np: notepad.exe %P%N";
    assert_eq!(named(&asked, "runs"), Some(runs), "{asked}");
    let button = json!({ "bar": bar, "button": 0 });
    let asked = call(&agent, "button_bars_run", button).await;
    assert_eq!(named(&asked, "item_name"), Some("Tools: Sums"), "{asked}");
    assert_eq!(named(&asked, "runs"), Some("calc.exe /x"), "{asked}");
}

/// `Backups`, a connection of a plugin's tree with the folder `/www`, and what its locations
/// start with.
async fn backups(built: &Built) -> String {
    let stored = PluginConnectionDraft {
        folder_id: None,
        name: "Backups".to_owned(),
        plugin_id: "019d0000-0000-7000-8000-0000000000e1".to_owned(),
        plugin_key: "a2V5".to_owned(),
        address: "https://storage.example.net/base".to_owned(),
        fields: std::collections::BTreeMap::default(),
        approved: true,
        signed_slots: Some(Vec::new()),
    };
    let id = built.db.create_plugin_connection(&stored).await;
    let id = id.expect("stored").0;
    let fake = FakeTree::connected(&built.engine, id, "Backups");
    fake.dir("/www").file("/www/index.html", b"x");
    format!("mem://{id}")
}

#[tokio::test]
async fn a_delete_names_its_servers_and_the_panel_its_own() {
    let mut built = Fixture::new().build().await;
    built.context.answer_within(Duration::from_secs(30));
    built.engine.attach_window();
    let at = backups(&built).await;
    web(&built).await;
    let agent = built.client().await;
    let shows = json!({ "panel": "left", "path": format!("{at}/www") });
    let shows = call(&agent, "navigate", shows).await;
    assert!(shows.get("code").is_none(), "{shows}");
    let server = format!("{at}/ (Backups, storage.example.net:443)");

    // Below the panel's folder: the panel's server.
    let asked = person(&built.engine, McpAnswer::Deny, async {});
    let below = json!({ "panel": "left", "sources": ["index.html"], "permanent": true });
    call(&agent, "ops_delete", below).await;
    let question = asked.await.expect("joins");
    assert_eq!(shown(&question, "remote_host"), Some(server.as_str()));
    assert!(
        question.panel.path.starts_with(&format!("{server}: ")),
        "{:?}",
        question.panel
    );

    // Written out, on two servers.
    let asked = person(&built.engine, McpAnswer::Deny, async {});
    let both = json!({ "panel": "left", "sources": ["index.html", "sftp://web/srv/a"], "permanent": true });
    call(&agent, "ops_delete", both).await;
    let question = asked.await.expect("joins");
    let servers = format!("2 servers: {WEB}, {server}");
    assert_eq!(shown(&question, "remote_host"), Some(servers.as_str()));

    // On this machine nothing is named.
    let asked = person(&built.engine, McpAnswer::Deny, async {});
    let here = json!({ "panel": "right", "sources": ["a.txt"], "permanent": true });
    call(&agent, "ops_delete", here).await;
    let question = asked.await.expect("joins");
    assert_eq!(shown(&question, "remote_host"), None);
    let root = built.root.path().display().to_string();
    assert_eq!(question.panel.path, root);
}

#[tokio::test]
async fn an_agent_is_told_no_address_of_a_plugins_connection() {
    let built = Fixture::new().with_codes().build().await;
    let at = backups(&built).await;
    let agent = built.client().await;
    let shows = json!({ "panel": "right", "path": format!("{at}/www") });
    call(&agent, "navigate", shows).await;
    std::fs::write(built.root.path().join("a.txt"), b"a").expect("write");
    for (tool, arguments) in [
        (
            "ops_delete",
            json!({ "panel": "right", "sources": ["index.html"], "permanent": true }),
        ),
        (
            "ops_copy",
            json!({ "panel": "left", "sources": ["a.txt"], "on_conflict": "overwrite" }),
        ),
    ] {
        let asked = call(&agent, tool, arguments).await;
        let server = format!("{at}/ (Backups)");
        assert_eq!(
            named(&asked, "remote_host"),
            Some(server.as_str()),
            "{tool}: {asked}"
        );
        assert!(!asked.to_string().contains("storage.example"), "{asked}");
    }
}
