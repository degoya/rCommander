//! RC-120-89: every tool that writes says where, and the question about a server is judged by
//! the place the command resolves.

use std::path::PathBuf;

use rc_engine::{
    AuthMethod, BackendId, CommandClass, ConnectionDraft, ConnectionKind, McpPin, PanelId, VfsPath,
    with_mcp_pins,
};
use serde_json::{Value, json};

use super::destinations::{NOWHERE, PLACES, SAVED_LIST, places};
use super::{remote, same_server, server_of};
use crate::test_support::{Built, Fixture};
use crate::tools::{HOST_TOOLS, IMPORT_TOOLS};

/// A new writing tool needs its place in `PLACES`, or a reason in `NOWHERE`.
#[test]
fn every_writing_tool_says_where_it_writes() {
    let mut said: Vec<&str> = PLACES
        .iter()
        .map(|(tool, _)| *tool)
        .chain(NOWHERE.iter().flat_map(|(_, tools)| tools.iter().copied()))
        .chain([SAVED_LIST])
        .chain(HOST_TOOLS.iter().copied())
        .chain(IMPORT_TOOLS.iter().copied())
        .collect();
    said.sort_unstable();
    let mut writing: Vec<String> = crate::tool_list::tool_classes()
        .into_iter()
        .filter(|(_, class)| !matches!(class, CommandClass::Read))
        .map(|(tool, _)| tool)
        .collect();
    writing.sort_unstable();
    assert_eq!(said, writing, "each writing tool once, and no other");
    assert!(NOWHERE.iter().all(|(reason, _)| !reason.is_empty()));
}

/// The arguments a place names are the tool's own, and a call that asks is frozen.
#[test]
fn a_place_names_arguments_of_its_tool() {
    let tools = crate::RcMcpServer::tools();
    for (name, places) in PLACES {
        let tool = tools
            .iter()
            .find(|tool| tool.name == *name)
            .unwrap_or_else(|| panic!("{name} is a tool"));
        let properties = tool.input_schema["properties"]
            .as_object()
            .expect("properties");
        assert!(!places.is_empty(), "{name}");
        for place in *places {
            let named = [
                Some(place.argument),
                place.when.map(|(argument, _)| argument),
                place.from.map(|(argument, _)| argument),
            ];
            for argument in named.into_iter().flatten() {
                assert!(properties.contains_key(argument), "{name}: {argument}");
            }
        }
        assert!(properties.contains_key("confirmation"), "{name}");
    }
}

/// Both panels local, and the FTP connection `srv` to `files.example`.
async fn setup() -> (Built, BackendId) {
    let built = Fixture::new().build().await;
    let draft = ConnectionDraft {
        kind: ConnectionKind::Ftp,
        auth_method: AuthMethod::Anonymous,
        ..ConnectionDraft::new("srv", "files.example")
    };
    let saved = built
        .db
        .create_connection(None, &draft)
        .await
        .expect("the person saved it");
    let server = BackendId::Ftp {
        connection_id: saved.id.0,
    };
    (built, server)
}

/// The host a call asks about while `panels` show folders of `server`.
async fn asks(
    built: &Built,
    server: &BackendId,
    panels: &[PanelId],
    tool: &str,
    arguments: Value,
) -> Option<String> {
    let pins = panels
        .iter()
        .map(|&panel| McpPin {
            panel,
            path: VfsPath {
                backend: server.clone(),
                path: PathBuf::from("/pub"),
            },
        })
        .collect();
    with_mcp_pins(pins, remote(&built.context, tool, arguments.as_object()))
        .await
        .map(|remote| remote.host)
}

const SRV: &str = "ftp://srv (files.example:21)";

#[tokio::test]
async fn a_place_below_a_server_s_panel_asks_and_names_it() {
    let (built, server) = setup().await;
    let left = [PanelId::Left];
    let right = [PanelId::Right];
    let both = PanelId::BOTH;
    for (panels, tool, arguments, asked) in [
        // The comment is the call's own text.
        (
            &left[..],
            "files_set_comment",
            json!({ "panel": "left", "path": "a.txt", "comment": "x" }),
            true,
        ),
        (
            &right[..],
            "files_set_comment",
            json!({ "panel": "left", "path": "a.txt", "comment": "x" }),
            false,
        ),
        // The other panel's folder, no target named.
        (
            &right[..],
            "archives_add",
            json!({ "panel": "left", "sources": ["a.txt"] }),
            true,
        ),
        (
            &right[..],
            "ops_copy",
            json!({ "panel": "left", "sources": ["a.txt"] }),
            true,
        ),
        // Blocks of one file land in the other one.
        (
            &right[..],
            "files_compare_apply",
            json!({ "left": "a", "right": "b", "direction": "left_to_right" }),
            true,
        ),
        (
            &right[..],
            "files_compare_apply",
            json!({ "left": "a", "right": "b", "direction": "right_to_left" }),
            false,
        ),
        (
            &both[..],
            "files_compare_apply",
            json!({ "left": "a", "right": "b", "direction": "left_to_right" }),
            false,
        ),
        // Split and combined where the file is: nothing leaves this machine.
        (
            &left[..],
            "files_split",
            json!({ "panel": "left", "path": "a.bin", "part_size": 1 }),
            false,
        ),
        (
            &left[..],
            "files_combine",
            json!({ "panel": "left", "path": "a.001", "target_dir": "/up" }),
            false,
        ),
        (&right[..], "ops_mkdir", json!({ "path": "x" }), false),
    ] {
        let host = asks(&built, &server, panels, tool, arguments.clone()).await;
        assert_eq!(host.as_deref(), asked.then_some(SRV), "{tool} {arguments}");
    }
}

/// A local file split or combined into a folder of the panel's server goes there: the step the
/// gate takes for both, with the source as Windows resolves a path with a drive.
#[tokio::test]
async fn a_local_file_written_to_a_server_asks() {
    let (built, server) = setup().await;
    let (engine, db) = (&built.engine, &built.db);
    for tool in ["files_split", "files_combine"] {
        assert_eq!(places(tool).len(), 1, "{tool}");
        assert!(places(tool)[0].from.is_some(), "{tool}");
    }
    let pin = McpPin {
        panel: PanelId::Left,
        path: VfsPath {
            backend: server.clone(),
            path: PathBuf::from("/pub"),
        },
    };
    let here = VfsPath::local("a.bin");
    let there = VfsPath {
        backend: server,
        path: PathBuf::from("/pub/a.bin"),
    };
    with_mcp_pins(vec![pin], async {
        let asked = server_of(engine, db, PanelId::Left, Some("/up"), Some(&here)).await;
        assert_eq!(asked.expect("a server").host, SRV);
        let kept = server_of(engine, db, PanelId::Left, Some("/up"), Some(&there)).await;
        assert_eq!(kept, None);
    })
    .await;
}

/// The whole call on Windows, where a path with a drive is this machine's whatever the panel
/// shows.
#[cfg(windows)]
#[tokio::test]
async fn a_file_with_a_drive_split_into_a_server_s_folder_asks() {
    let (built, server) = setup().await;
    let left = [PanelId::Left];
    for (tool, name) in [("files_split", "a.bin"), ("files_combine", "a.001")] {
        let file = format!(r"C:\data\{name}");
        for (target, asked) in [("/up", Some(SRV)), (r"C:\out", None)] {
            let arguments =
                json!({ "panel": "left", "path": file, "part_size": 1, "target_dir": target });
            let host = asks(&built, &server, &left, tool, arguments).await;
            assert_eq!(host.as_deref(), asked, "{tool} {target}");
        }
        // Beside the file, so on this machine.
        let beside = json!({ "panel": "left", "path": file, "part_size": 1 });
        assert_eq!(asks(&built, &server, &left, tool, beside).await, None);
    }
}

#[test]
fn one_server_is_told_from_another_and_from_this_machine() {
    let ftp = |connection_id| BackendId::Ftp { connection_id };
    let device = |name: &str| BackendId::Device {
        device: name.to_owned(),
    };
    assert!(same_server(&ftp(1), &ftp(1)));
    assert!(same_server(&BackendId::sftp(1), &BackendId::sftp(1)));
    assert!(same_server(&device("a"), &device("a")));
    for (a, b) in [
        (ftp(1), ftp(2)),
        (ftp(1), BackendId::sftp(1)),
        (device("a"), device("b")),
        (BackendId::Local, ftp(1)),
        (BackendId::Local, BackendId::Local),
    ] {
        assert!(!same_server(&a, &b), "{a:?} {b:?}");
    }
}
