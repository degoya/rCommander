//! RC-120-51: a `file://` location is judged as the place the command reads - by the network
//! gate, the panel gate, the read and the write guard and the question about a server - in each
//! of its forms (`file:///`, `file://localhost/`, `%XX`), and a location with another host has
//! no local reading: its command answers `invalid_params`.

use std::{fs, path::Path};

use rc_engine::{
    AuthMethod, BackendId, ConnectionDraft, ConnectionKind, McpPin, PanelId, VfsPath,
    settings::MCP_ASK_OUTSIDE_PANELS_KEY, with_mcp_pins,
};
use serde_json::{Value, json};

use super::{LOCATED, locates};
use crate::{
    RcMcpServer,
    remote_ask::{Remote, remote},
    test_support::{Built, Fixture, call},
    unc::PATH_ARGUMENTS,
};

/// `path` as a `file://` location: `/tmp/x` is `file:///tmp/x`, `C:\x` is `file:///C:/x`.
fn url_of(path: &Path) -> String {
    let text = path.display().to_string().replace('\\', "/");
    if text.starts_with('/') {
        format!("file://{text}")
    } else {
        format!("file:///{text}")
    }
}

/// [`url_of`] for `name` in `folder`, every byte of the name escaped.
fn url_escaped(folder: &Path, name: &str) -> String {
    let escaped: String = name.bytes().map(|byte| format!("%{byte:02X}")).collect();
    format!("{}/{escaped}", url_of(folder))
}

/// `folder/name` in each form: without a host, with `localhost` and the scheme in capitals, and
/// with its name escaped.
fn forms(folder: &Path, name: &str) -> [String; 3] {
    let plain = url_of(&folder.join(name));
    [
        plain.clone(),
        plain.replacen("file://", "FILE://localhost", 1),
        url_escaped(folder, name),
    ]
}

/// `root/` with `a.txt`, `notes.txt` and `docs/`, both panels there.
async fn setup() -> Built {
    let fixture = Fixture::new();
    fs::write(fixture.root().join("a.txt"), b"a").expect("write");
    fs::write(fixture.root().join("notes.txt"), "inside").expect("write");
    fs::create_dir(fixture.root().join("docs")).expect("mkdir");
    fixture.build().await
}

#[test]
fn every_located_argument_is_a_path_argument_its_tool_takes() {
    let tools = RcMcpServer::router().list_all();
    for (tool, arguments) in LOCATED {
        let listed = tools
            .iter()
            .find(|listed| listed.name == *tool)
            .unwrap_or_else(|| panic!("no tool {tool}"));
        let properties = listed
            .input_schema
            .get("properties")
            .and_then(Value::as_object)
            .unwrap_or_else(|| panic!("{tool} takes arguments"));
        for argument in *arguments {
            assert!(properties.contains_key(*argument), "{tool}.{argument}");
            assert!(PATH_ARGUMENTS.contains(argument), "{tool}.{argument}");
        }
    }
    assert!(locates("ops_copy", "target"));
    assert!(!locates("ops_copy", "rename_mask"));
    assert!(!locates("archives_extract", "target"));
}

/// The reading tools of [`LOCATED`] and `navigate` take the location in each form, and no answer
/// writes the scheme out.
#[tokio::test]
async fn the_located_tools_read_a_location_in_each_form() {
    let built = setup().await;
    let client = built.client().await;
    let root = built.root.path();
    let unwritten = |answer: &Value| {
        let text = answer.to_string().to_lowercase();
        assert!(!text.contains("file://"), "{text}");
    };
    for written in forms(root, "notes.txt") {
        let text = call(&client, "files_read_text", json!({ "path": written })).await;
        assert_eq!(text["text"], "inside", "{written}: {text}");
        unwritten(&text);
        for tool in ["files_read_hex", "files_stat"] {
            let answer = call(&client, tool, json!({ "path": written })).await;
            assert!(answer.get("code").is_none(), "{tool} {written}: {answer}");
            unwritten(&answer);
        }
    }
    for written in forms(root, "docs") {
        let listed = call(&client, "list_dir", json!({ "path": written })).await;
        assert!(listed.get("code").is_none(), "{written}: {listed}");
        unwritten(&listed);
        let shown = call(&client, "navigate", json!({ "path": written })).await;
        assert!(shown.get("code").is_none(), "{written}: {shown}");
        unwritten(&shown);
        assert_eq!(
            built.engine.panel_path(PanelId::Left),
            VfsPath::local(root.join("docs")),
            "{written}"
        );
        call(&client, "navigate", json!({ "path": ".." })).await;
    }
}

/// Another host is no second way to write a share: nothing is opened, the command refuses.
#[tokio::test]
async fn a_location_with_another_host_is_refused_by_every_located_tool() {
    let built = setup().await;
    let client = built.client().await;
    let written = "file://nas/share/x";
    for (tool, arguments) in [
        ("files_read_text", json!({ "path": written })),
        ("files_read_hex", json!({ "path": written })),
        ("files_stat", json!({ "path": written })),
        ("list_dir", json!({ "path": written })),
        ("navigate", json!({ "path": written })),
        ("ops_mkdir", json!({ "path": written })),
        (
            "ops_copy",
            json!({ "sources": ["a.txt"], "target": written }),
        ),
        ("ops_move", json!({ "sources": [written] })),
    ] {
        let refused = call(&client, tool, arguments).await;
        assert_eq!(refused["code"], "invalid_params", "{tool}: {refused}");
    }
}

/// `unc.rs`: a share or a device path behind the scheme is refused as if written plainly.
#[tokio::test]
async fn a_share_behind_a_location_is_refused_as_a_network_path() {
    let built = setup().await;
    let client = built.client().await;
    for written in [
        "file:////nas/share/x",
        "FILE://localhost//nas/share/x",
        "file:///%5C%5Cnas%5Cshare%5Cx",
        "file:///%2F%2Fnas/share/x",
        "file:////nas/share/%2E%2E/x",
        "file:///%5C%5C.%5Cpipe%5Cx",
    ] {
        for (tool, arguments) in [
            ("files_stat", json!({ "path": written })),
            ("files_read_text", json!({ "path": written })),
            ("list_dir", json!({ "path": written })),
            ("navigate", json!({ "path": written })),
            ("ops_mkdir", json!({ "path": written })),
            (
                "ops_copy",
                json!({ "sources": ["a.txt"], "target": written }),
            ),
            ("ops_delete", json!({ "sources": [written] })),
        ] {
            let refused = call(&client, tool, arguments).await;
            assert_eq!(
                refused["code"], "network_path",
                "{tool} {written}: {refused}"
            );
        }
    }
    // Another host names no share to the gate: the command refuses the location itself.
    let other = call(
        &client,
        "files_stat",
        json!({ "path": "file://nas/share/x" }),
    )
    .await;
    assert_eq!(other["code"], "invalid_params", "{other}");
}

/// `roots.rs`: a location outside the panels' folders asks, one inside them does not.
#[tokio::test]
async fn a_location_outside_the_panels_asks_first() {
    let outside = tempfile::tempdir().expect("outside");
    fs::write(outside.path().join("token.txt"), "hunter2").expect("secret");
    let built = setup().await;
    let client = built.client().await;
    let read = |path: String| {
        let client = &client;
        async move { call(client, "files_read_text", json!({ "path": path })).await }
    };

    // Off by default: as a path would be read.
    for written in forms(outside.path(), "token.txt") {
        let unasked = read(written.clone()).await;
        assert_eq!(unasked["text"], "hunter2", "{written}: {unasked}");
    }
    built
        .db
        .set(MCP_ASK_OUTSIDE_PANELS_KEY, &true)
        .await
        .expect("switched on");
    for written in forms(outside.path(), "token.txt") {
        let asked = read(written.clone()).await;
        assert_eq!(asked["code"], "headless_ask_denied", "{written}: {asked}");
    }
    for written in forms(built.root.path(), "notes.txt") {
        let inside = read(written.clone()).await;
        assert_eq!(inside["text"], "inside", "{written}: {inside}");
    }
    let other = read("file://elsewhere/token.txt".to_owned()).await;
    assert_eq!(other["code"], "invalid_params", "{other}");
}

/// `guard.rs`: a key behind a location is refused - by its name once the escapes are undone,
/// and by where a link really leads.
#[tokio::test]
async fn a_sensitive_file_behind_a_location_is_not_read() {
    let outside = tempfile::tempdir().expect("outside");
    let ssh = outside.path().join(".ssh");
    fs::create_dir(&ssh).expect("mkdir");
    fs::write(ssh.join("id_rsa"), "key").expect("key");
    let built = setup().await;
    let client = built.client().await;
    let mut written = forms(&ssh, "id_rsa").to_vec();
    written.push(format!("{}/%2Essh/id_rsa", url_of(outside.path())));
    written.push(format!("{}/x/%2E%2E/.ssh/id_rsa", url_of(outside.path())));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(ssh.join("id_rsa"), outside.path().join("plain")).expect("link");
        written.extend(forms(outside.path(), "plain"));
    }
    for written in written {
        let guarded = crate::guard::refuse_sensitive(&built.engine, None, &written).await;
        assert!(guarded.is_some(), "{written}");
        for tool in ["files_read_text", "files_read_hex"] {
            let refused = call(&client, tool, json!({ "path": written })).await;
            assert_eq!(
                refused["code"], "sensitive_path",
                "{tool} {written}: {refused}"
            );
        }
    }
    // Another host is refused by the location's reading; a name the read guard knows would be
    // refused before it (the guards judge every reading), so the name here is a plain one.
    let other = call(
        &client,
        "files_read_text",
        json!({ "path": "file://nas/notes.txt" }),
    )
    .await;
    assert_eq!(other["code"], "invalid_params", "{other}");
}

/// `guard_write.rs`, through the tools that locate where they write: a protected place behind a
/// location is refused.
#[tokio::test]
async fn a_protected_place_behind_a_location_is_not_written() {
    let outside = tempfile::tempdir().expect("outside");
    let ssh = outside.path().join(".ssh");
    fs::create_dir(&ssh).expect("mkdir");
    let built = setup().await;
    let client = built.client().await;
    let mut folders = forms(outside.path(), ".ssh").to_vec();
    folders.push(format!("{}/x/%2E%2E/%2Essh", url_of(outside.path())));
    for folder in folders {
        for (tool, arguments) in [
            ("ops_mkdir", json!({ "path": format!("{folder}/new") })),
            ("ops_mkdir", json!({ "path": folder })),
            (
                "ops_copy",
                json!({ "sources": ["a.txt"], "target": folder }),
            ),
            (
                "ops_move",
                json!({ "sources": ["a.txt"], "target": folder }),
            ),
        ] {
            let refused = call(&client, tool, arguments).await;
            assert_eq!(
                refused["code"], "protected_target",
                "{tool} {folder}: {refused}"
            );
        }
    }
    assert!(built.root.path().join("a.txt").exists(), "nothing moved");
    assert!(!ssh.join("new").exists() && !ssh.join("a.txt").exists());
    // A source taken away from there is refused as well.
    fs::write(ssh.join("config"), "x").expect("config");
    for source in forms(&ssh, "config") {
        let refused = call(&client, "ops_move", json!({ "sources": [source] })).await;
        assert_eq!(refused["code"], "protected_target", "{source}: {refused}");
    }
    let other = call(
        &client,
        "ops_mkdir",
        json!({ "path": "file://nas/.ssh/new" }),
    )
    .await;
    assert_eq!(other["code"], "invalid_params", "{other}");
}

/// The server `remote_ask.rs` finds for a call of `tool` while the right panel shows `server`.
async fn from_a_server_panel(
    built: &Built,
    server: &VfsPath,
    tool: &str,
    arguments: Value,
) -> Option<Remote> {
    let pins = vec![McpPin {
        panel: PanelId::Right,
        path: server.clone(),
    }];
    with_mcp_pins(pins, remote(&built.context, tool, arguments.as_object())).await
}

/// `remote_ask.rs`: a copy into a location is one to this machine while the other panel shows a
/// server - for the tools that locate their target, and only for a location the engine reads.
#[tokio::test]
async fn a_local_target_from_a_server_panel_asks_about_no_server() {
    let built = setup().await;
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
    let server = VfsPath {
        backend: BackendId::Ftp {
            connection_id: saved.id.0,
        },
        path: "/pub".into(),
    };
    let root = built.root.path();
    for tool in ["ops_copy", "ops_move"] {
        // Below the server's folder, and the folder itself: asked about, as before.
        for arguments in [
            json!({ "sources": ["a.txt"], "target": "up" }),
            json!({ "sources": ["a.txt"] }),
            json!({ "sources": ["a.txt"], "target": "file://srv/up" }),
        ] {
            let asked = from_a_server_panel(&built, &server, tool, arguments.clone()).await;
            assert!(asked.is_some(), "{tool} {arguments}");
        }
        for written in forms(root, "docs") {
            let arguments = json!({ "sources": ["a.txt"], "target": written });
            let asked = from_a_server_panel(&built, &server, tool, arguments).await;
            assert_eq!(asked, None, "{tool} {written}");
        }
    }
    // A tool that does not locate its target reads the same text below the server's folder.
    let [written, ..] = forms(root, "docs");
    for (tool, arguments) in [
        ("archives_extract", json!({ "target": written })),
        ("archives_pack", json!({ "target": written })),
        ("dirs_sync_apply", json!({ "right": written })),
    ] {
        let asked = from_a_server_panel(&built, &server, tool, arguments).await;
        assert!(asked.is_some(), "{tool}");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_guard_judges_every_reading_of_a_location() {
    let built = setup().await;
    let root = built.root.path();
    let both = super::readings(&built.engine, None, "file:///etc/%73hadow");
    assert_eq!(
        both,
        [
            VfsPath::local(root.join("file:/etc/%73hadow")),
            VfsPath::local("/etc/shadow"),
        ]
    );
    assert_eq!(super::readings(&built.engine, None, "docs").len(), 1);
    assert_eq!(
        super::readings(&built.engine, None, "file://nas/x").len(),
        1
    );
    assert_eq!(
        super::readings(&built.engine, None, "sftp://box/x").len(),
        1
    );
}

/// The question shows the place a located argument names, its escapes undone, still under the
/// scheme; an argument its tool does not locate and a location that is refused stay as written.
#[cfg(unix)]
#[test]
fn a_question_shows_the_place_a_located_argument_names() {
    let mut call = json!({
        "sources": ["file:///home/me/%70hotos", "notes.txt", "sftp://box/x%41"],
        "target": "FILE://localhost/tmp/a%20b/../c",
        "rename_mask": "file:///x%41",
    });
    super::as_read("ops_copy", call.as_object_mut().expect("an object"));
    assert_eq!(
        call["sources"],
        json!(["file:///home/me/photos", "notes.txt", "sftp://box/x%41"])
    );
    assert_eq!(call["target"], "file:///tmp/c");
    assert_eq!(call["rename_mask"], "file:///x%41");

    for (tool, written) in [
        ("archives_extract", "file:///tmp/a%20b"),
        ("ops_copy", "file://nas/a%20b"),
        ("ops_copy", "file:///tmp/a?b"),
    ] {
        let mut call = json!({ "target": written });
        super::as_read(tool, call.as_object_mut().expect("an object"));
        assert_eq!(call["target"], written, "{tool}");
    }
}

/// End to end: the question about a delete names the entry, not its escapes.
#[tokio::test]
async fn a_question_about_a_delete_names_the_entry_behind_its_escapes() {
    let fixture = Fixture::new().with_codes();
    fs::write(fixture.root().join("a.txt"), b"a").expect("write");
    let built = fixture.build().await;
    let client = built.client().await;
    let written = url_escaped(built.root.path(), "a.txt");
    assert!(!written.contains("a.txt"), "{written}");
    let asked = call(&client, "ops_delete", json!({ "sources": [written] })).await;
    assert_eq!(asked["confirmation_required"], true, "{asked}");
    let sources = asked["arguments"]
        .as_array()
        .and_then(|shown| shown.iter().find(|shown| shown["name"] == "sources"))
        .and_then(|shown| shown["value"].as_str())
        .unwrap_or_else(|| panic!("sources are shown: {asked}"));
    assert!(sources.contains("a.txt"), "{sources}");
    assert!(!sources.contains('%'), "{sources}");
    assert!(built.root.path().join("a.txt").exists(), "asked, not done");
}
