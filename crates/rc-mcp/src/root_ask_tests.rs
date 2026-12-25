//! An agent beside a server's files as root (RC-120-78), end to end: an in-process SSH server with
//! a `sudo`, an MCP client, and a person at the window who counts what is asked.

use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use rc_engine::{
    Command, CommandClass, ConnectionDraft, ConnectionId, EngineEvent, McpAnswer, McpQuestion,
    OpenTabRequest, Outcome, PanelId, PanelRequest, SecretKind, SecretParam, TabRequest,
    settings::{MCP_CODE_MODE_KEY, MCP_HEADLESS_CODE_KEY},
};
use rc_ops::{ConflictChoice, JobKind, JobOptions, JobSpec, JobState};
use rc_remote::{
    OfferedKey,
    testkit::{PASSWORD, ServerOptions, SftpServe, Sudo, SudoRule, TestServer, host_key_a},
    trust,
};
use rmcp::{RoleClient, service::RunningService};
use serde_json::{Value, json};

use crate::test_support::{Built, Fixture, call, connect, url_of};

/// A name only root sees.
const SECRET_NAME: &str = "mine.txt";
const SECRET_TEXT: &str = "the text only root reads";

struct Setup {
    built: Built,
    client: RunningService<RoleClient, ()>,
    disk: tempfile::TempDir,
    _served: tempfile::TempDir,
    _server: TestServer,
    id: ConnectionId,
    asked: Arc<Mutex<Vec<McpQuestion>>>,
}

/// A server whose files as root a person switched on and shows in the left panel, at `/root`.
async fn setup(within: Duration) -> Setup {
    let mut built = Fixture::new()
        .with_agent_sources(Vec::new())
        .with_created_vault()
        .build()
        .await;
    built.context.answer_within(within);
    let (served, disk) = (folder(), folder());
    for dir in ["home/tester", "usr/lib/openssh"] {
        std::fs::create_dir_all(served.path().join(dir)).expect("a folder");
    }
    std::fs::write(served.path().join("usr/lib/openssh/sftp-server"), b"").expect("the program");
    for dir in ["root", "home/tester"] {
        std::fs::create_dir_all(disk.path().join(dir)).expect("a folder");
    }
    std::fs::write(disk.path().join("root").join(SECRET_NAME), SECRET_TEXT).expect("a file");
    let mut serve = SftpServe::new(served.path());
    serve.home = "/home/tester".to_owned();
    serve.sudo = Some(Sudo::new(SudoRule::Free, disk.path()));
    let server = TestServer::start(ServerOptions {
        sftp: Some(serve),
        ..ServerOptions::new(host_key_a())
    })
    .await;
    let id = connection(&built, server.port).await;
    let client = connect(&built.context).await;
    let setup = Setup {
        built,
        client,
        disk,
        _served: served,
        _server: server,
        id,
        asked: Arc::default(),
    };
    setup.option(true).await;
    setup
        .person(Command::ChangeDrive {
            panel: Some(PanelId::Left),
            drive: format!("server:{id}"),
        })
        .await;
    setup.navigate("/root").await;
    setup
}

fn folder() -> tempfile::TempDir {
    tempfile::tempdir().expect("temp dir")
}

async fn connection(built: &Built, port: u16) -> ConnectionId {
    let draft = ConnectionDraft {
        port: Some(i64::from(port)),
        username: Some("tester".to_owned()),
        ..ConnectionDraft::new("box", "127.0.0.1")
    };
    let created = built
        .engine
        .dispatch(Command::CreateConnection {
            folder_id: None,
            connection: draft,
        })
        .await;
    let Ok(Outcome::Connection { connection }) = created else {
        panic!("a connection");
    };
    built
        .engine
        .dispatch(Command::SaveConnection(rc_engine::SaveConnectionRequest {
            fields: rc_engine::SaveFields::Update {
                id: connection.id,
                patch: rc_engine::ConnectionPatch::default(),
            },
            secrets: vec![rc_engine::SecretChange::Set {
                kind: SecretKind::Password,
                value: SecretParam::from(PASSWORD),
            }],
            login_script: None,
            favourite: None,
            credential: None,
        }))
        .await
        .expect("password stored");
    let offered = OfferedKey::from_public_key(host_key_a().public_key()).expect("a key");
    trust::trust(&built.db, "127.0.0.1", port, offered)
        .await
        .expect("trusted");
    connection.id
}

impl Setup {
    async fn person(&self, command: Command) -> Outcome {
        self.built.engine.dispatch(command).await.expect("done")
    }

    async fn navigate(&self, path: &str) {
        self.person(Command::Navigate {
            panel: Some(PanelId::Left),
            path: path.to_owned(),
        })
        .await;
    }

    async fn option(&self, enabled: bool) {
        self.person(Command::SetRootFiles {
            id: self.id,
            files: rc_db::RootFiles {
                enabled,
                server_path: None,
            },
        })
        .await;
    }

    /// The person leaves root's files in a tab behind one on this machine.
    async fn root_behind(&self) {
        self.person(Command::OpenTab(OpenTabRequest {
            panel: Some(PanelId::Right),
            other: true,
            ..OpenTabRequest::default()
        }))
        .await;
        let engine = &self.built.engine;
        assert!(!engine.shows_root(), "no panel shows root's files");
        assert!(engine.tabs(PanelId::Left)[0].path.backend.is_root());
    }

    /// A window whose person answers every question with `answer`.
    fn window(&self, answer: McpAnswer) {
        let engine = self.built.engine.clone();
        engine.attach_window();
        let (mut events, asked) = (engine.subscribe(), Arc::clone(&self.asked));
        tokio::spawn(async move {
            while let Ok(event) = events.recv().await {
                if let EngineEvent::McpQuestion { question } = event {
                    let id = question.id;
                    asked.lock().expect("asked").push(*question);
                    let _ = engine
                        .dispatch(Command::AnswerMcpQuestion {
                            question: id,
                            answer,
                        })
                        .await;
                }
            }
        });
    }

    /// What was asked since the last call, by class.
    fn asked(&self) -> Vec<CommandClass> {
        let asked = std::mem::take(&mut *self.asked.lock().expect("asked"));
        for question in &asked {
            let root = question.arguments.iter().find(|a| a.name == "root_files");
            if question.class == CommandClass::Read {
                let shown = &root.expect("files as root are named").value;
                assert!(
                    shown.starts_with("sftp://box (tester@127.0.0.1:"),
                    "{shown}"
                );
            }
        }
        asked.iter().map(|question| question.class).collect()
    }

    /// The answer of `tool`, which never holds what only root sees when it is a refusal.
    async fn agent(&self, tool: &str, arguments: Value) -> Value {
        let answer = call(&self.client, tool, arguments).await;
        if answer.get("code").is_some() {
            let text = answer.to_string();
            assert!(!text.contains(SECRET_NAME), "{text}");
            assert!(!text.contains(SECRET_TEXT), "{text}");
        }
        answer
    }

    async fn job(&self, answer: &Value) {
        let id = serde_json::from_value(answer["id"].clone()).expect("a job");
        let done = self.built.engine.ops().wait(id).await.expect("ends");
        assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
    }
}

const SOON: Duration = Duration::from_secs(30);
const READ: CommandClass = CommandClass::Read;
const DESTRUCTIVE: CommandClass = CommandClass::Destructive;

#[tokio::test]
async fn reading_is_asked_once_per_connection_until_root_is_switched_off() {
    let setup = setup(SOON).await;
    setup.window(McpAnswer::Allow);
    let listed = setup.agent("list_dir", json!({})).await;
    assert_eq!(listed["entries"][0]["name"], SECRET_NAME, "{listed}");
    assert_eq!(setup.asked(), [READ]);
    let read = setup
        .agent("files_read_text", json!({ "path": SECRET_NAME }))
        .await;
    assert!(read.to_string().contains(SECRET_TEXT), "{read}");
    setup.agent("get_panel_state", json!({})).await;
    setup
        .agent(
            "files_checksum",
            json!({ "paths": [SECRET_NAME], "algorithm": "sha256" }),
        )
        .await;
    assert_eq!(setup.asked(), [], "once per connection");

    setup.option(false).await;
    assert!(!setup.built.engine.root_read_allowed(setup.id));
    setup.option(true).await;
    setup.navigate("sftp://box/home/tester").await;
    setup
        .person(Command::ChangeDrive {
            panel: Some(PanelId::Left),
            drive: format!("server:{}", setup.id),
        })
        .await;
    setup.agent("list_dir", json!({})).await;
    assert_eq!(setup.asked(), [READ], "asked again after it was off");
}

#[tokio::test]
async fn every_way_to_names_and_content_is_refused_without_a_yes() {
    let setup = setup(SOON).await;
    let all = json!([{ "name": "All" }]);
    setup.built.db.set("search.saved", &all).await.expect("set");
    setup.window(McpAnswer::Deny);
    for (tool, arguments) in [
        ("list_dir", json!({})),
        ("get_panel_state", json!({})),
        ("files_stat", json!({ "path": SECRET_NAME })),
        ("files_read_text", json!({ "path": SECRET_NAME })),
        ("files_read_hex", json!({ "path": SECRET_NAME })),
        ("files_search", json!({ "name": "*" })),
        ("files_find_duplicates", json!({ "saved": "All" })),
        (
            "files_checksum",
            json!({ "paths": [SECRET_NAME], "algorithm": "sha256" }),
        ),
        ("files_disk_usage", json!({})),
        (
            "files_compare",
            json!({ "left": SECRET_NAME, "right": SECRET_NAME }),
        ),
        ("dirs_compare", json!({})),
        ("archives_list", json!({ "path": "/root/a.zip" })),
        ("navigate", json!({ "path": ".." })),
        ("panel_select", json!({ "action": "all" })),
        ("tab_list", json!({})),
    ] {
        let refused = setup.agent(tool, arguments).await;
        // A tool this list calls with the wrong arguments would pass unseen.
        assert_eq!(refused["code"], "denied_by_user", "{tool}: {refused}");
        assert_eq!(setup.asked(), [READ], "{tool}");
    }
}

#[tokio::test]
async fn without_an_answer_or_a_window_it_is_refused() {
    let setup = setup(Duration::from_millis(100)).await;
    // Confirmation codes are no person.
    setup
        .built
        .db
        .set(MCP_HEADLESS_CODE_KEY, &true)
        .await
        .expect("codes");
    let refused = setup.agent("list_dir", json!({})).await;
    assert_eq!(refused["code"], "headless_ask_denied", "{refused}");
    setup.built.engine.attach_window();
    let refused = setup.agent("list_dir", json!({})).await;
    assert_eq!(refused["code"], "timed_out", "{refused}");
}

#[tokio::test]
async fn a_tab_behind_another_one_is_asked_about_too() {
    let setup = setup(SOON).await;
    setup.root_behind().await;
    setup.window(McpAnswer::Deny);
    let tabs = setup.agent("tab_list", json!({ "panel": "left" })).await;
    assert_eq!(tabs["code"], "denied_by_user", "{tabs}");
    let tab = setup.built.engine.tabs(PanelId::Left)[0].id;
    let shown = setup
        .agent("tab_select", json!({ "panel": "left", "tab": tab }))
        .await;
    assert_eq!(shown["code"], "denied_by_user", "{shown}");
    assert_eq!(setup.asked(), [READ, READ]);
}

/// A closed tab on root's files needs the person's word as an open one does (RC-130-74), and with
/// the files as root switched off nobody opens it; it is not lost either way.
#[tokio::test]
async fn a_closed_tab_on_roots_files_is_asked_about_too() {
    let setup = setup(SOON).await;
    setup.root_behind().await;
    let engine = &setup.built.engine;
    let tab = engine.tabs(PanelId::Left)[0].id;
    setup
        .person(Command::CloseTab(TabRequest {
            panel: Some(PanelId::Left),
            tab: Some(tab),
        }))
        .await;
    setup.window(McpAnswer::Deny);
    let refused = setup.agent("tab_reopen", json!({ "panel": "left" })).await;
    assert_eq!(refused["code"], "denied_by_user", "{refused}");
    assert_eq!(setup.asked(), [READ]);
    assert!(engine.can_reopen_tab(PanelId::Left) && !engine.shows_root());

    setup.option(false).await;
    let refused = setup.agent("tab_reopen", json!({ "panel": "left" })).await;
    assert_eq!(refused["code"], "root_files_off", "{refused}");
    let reopen = || {
        Command::ReopenTab(PanelRequest {
            panel: Some(PanelId::Left),
        })
    };
    let refused = engine.dispatch(reopen()).await.expect_err("switched off");
    assert_eq!(refused.code(), "root_files_off");
    assert!(engine.can_reopen_tab(PanelId::Left));

    setup.option(true).await;
    setup.person(reopen()).await;
    assert!(engine.shows_root(), "the person opens it");
    assert!(!engine.can_reopen_tab(PanelId::Left));
}

#[tokio::test]
async fn writing_through_a_waiting_job_is_asked_each_time() {
    let setup = setup(SOON).await;
    let root = setup.built.engine.panel(PanelId::Left).path;
    setup.root_behind().await;
    let ops = setup.built.engine.ops();
    let made = |name: &str| setup.disk.path().join("root").join(name);
    let waiting = |name: &str| {
        let list = ops.create_list(name).expect("a list").id;
        ops.pause_list(list).expect("stopped");
        let spec = JobSpec {
            kind: JobKind::Mkdir {
                path: root.join(name),
            },
            options: JobOptions::default(),
        };
        let job = ops.submit_into(spec, None, list).expect("waits").id;
        (list, job)
    };
    let (first, second) = (waiting("one"), waiting("two"));
    setup.window(McpAnswer::Allow);
    for ((list, job), name, asked) in [
        (first, "one", vec![DESTRUCTIVE, READ]),
        (second, "two", vec![DESTRUCTIVE]),
    ] {
        setup.agent("queue_start", json!({ "list": list })).await;
        assert_eq!(setup.asked(), asked, "{name}");
        ops.wait(job).await.expect("ends");
        assert!(made(name).is_dir(), "{name}");
    }
}

#[tokio::test]
async fn a_denied_write_through_a_waiting_job_starts_nothing() {
    let setup = setup(SOON).await;
    let root = setup.built.engine.panel(PanelId::Left).path;
    setup.root_behind().await;
    let ops = setup.built.engine.ops();
    let list = ops.create_list("later").expect("a list").id;
    ops.pause_list(list).expect("stopped");
    let spec = JobSpec {
        kind: JobKind::Mkdir {
            path: root.join("never"),
        },
        options: JobOptions::default(),
    };
    ops.submit_into(spec, None, list).expect("waits");
    setup.window(McpAnswer::Deny);
    let refused = setup.agent("queue_start", json!({ "list": list })).await;
    assert_eq!(refused["code"], "denied_by_user", "{refused}");
    assert_eq!(setup.asked(), [DESTRUCTIVE]);
    let started = ops
        .lists()
        .iter()
        .any(|held| held.id == list && held.started);
    assert!(!started, "the list still waits");
}

#[tokio::test]
async fn a_copy_to_this_machine_needs_both_answers() {
    let setup = setup(SOON).await;
    setup.window(McpAnswer::Allow);
    let target = setup.built.root.path().join("out");
    std::fs::create_dir(&target).expect("a folder");
    let copy = json!({
        "sources": [SECRET_NAME],
        "target": url_of(&target),
    });
    let copied = setup.agent("ops_copy", copy).await;
    assert_eq!(setup.asked(), [DESTRUCTIVE, READ], "{copied}");
    setup.job(&copied).await;
    assert!(Path::new(&target).join(SECRET_NAME).is_file());
}

#[tokio::test]
async fn an_archive_among_roots_files_is_roots_too() {
    let setup = setup(SOON).await;
    let engine = &setup.built.engine;
    std::fs::write(setup.built.root.path().join("inside.txt"), b"in").expect("a file");
    let packed = JobSpec {
        kind: JobKind::Pack {
            sources: vec![rc_vfs::VfsPath::local(
                setup.built.root.path().join("inside.txt"),
            )],
            target: rc_vfs::VfsPath::local(setup.built.root.path().join("a.zip")),
            settings: rc_ops::PackSettings::default(),
            there: Default::default(),
        },
        options: JobOptions {
            on_conflict: Some(ConflictChoice::Overwrite),
            ..JobOptions::default()
        },
    };
    let job = engine.ops().submit(packed).expect("queued").id;
    engine.ops().wait(job).await.expect("packed");
    let there = setup.disk.path().join("root/a.zip");
    std::fs::copy(setup.built.root.path().join("a.zip"), there).expect("on the server");
    let listed = async || {
        setup
            .agent("archives_list", json!({ "path": "a.zip" }))
            .await
    };
    setup.window(McpAnswer::Allow);
    let inside = listed().await;
    assert!(inside.to_string().contains("inside.txt"), "{inside}");
    assert_eq!(setup.asked(), [READ]);
    // The archive stays open; the yes to it does not once it is taken back.
    setup.person(Command::RevokeMcpGrants {}).await;
    listed().await;
    assert_eq!(setup.asked(), [READ], "asked again");
}

#[tokio::test]
async fn a_program_asks_nobody_and_reads_once_a_person_allowed_it() {
    let setup = setup(SOON).await;
    setup
        .built
        .db
        .set(MCP_CODE_MODE_KEY, &true)
        .await
        .expect("switched on");
    setup.window(McpAnswer::Allow);
    let program = json!({ "code":
        "try { return await rc.call('list_dir', {}); } catch (e) { return e.code; }" });
    let refused = setup.agent("code_execute", program.clone()).await;
    assert!(refused.to_string().contains("root_files_ask"), "{refused}");
    assert!(!refused.to_string().contains(SECRET_NAME), "{refused}");
    assert_eq!(setup.asked(), []);
    setup.agent("list_dir", json!({})).await;
    assert_eq!(setup.asked(), [READ]);
    let read = setup.agent("code_execute", program).await;
    assert!(read.to_string().contains(SECRET_NAME), "{read}");
    assert_eq!(setup.asked(), []);
}
