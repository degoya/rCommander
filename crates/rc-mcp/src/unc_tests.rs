//! Network shares from an agent (RC-080-10): the rules on the arguments alone, and the tools over
//! an in-process pipe.

use rc_engine::{
    Command, CreateWorkspaceRequest, Drive, DriveGroup, DriveKind, DriveState, NetworkPath,
    VfsPath, WorkspaceSpec, network_path,
};
use rmcp::{RoleClient, model::CallToolRequestParams, service::RunningService};
use serde_json::{Value, json};
use tempfile::TempDir;

use super::{
    NAME_ARGUMENTS, PATH_ARGUMENTS, mapped, network_arguments, refused_whatever_is_mapped,
};
use crate::RcMcpServer;
use crate::test_support::Fixture;

fn object(value: Value) -> rmcp::model::JsonObject {
    value.as_object().cloned().unwrap_or_default()
}

fn named(tool: &str, arguments: Value) -> Vec<String> {
    network_arguments(tool, &object(arguments))
        .into_iter()
        .map(|(text, _)| text)
        .collect()
}

#[test]
fn every_path_argument_is_judged_and_nothing_else() {
    assert_eq!(
        named("list_dir", json!({ "path": r"\\attacker\share" })),
        [r"\\attacker\share"]
    );
    assert_eq!(
        named(
            "ops_copy",
            json!({ "sources": ["C:\\a", "//attacker/share/b"], "target": r"\\?\UNC\x\y" })
        )
        .len(),
        2
    );
    assert_eq!(
        named("terminal_open", json!({ "cwd": r"\\.\pipe\x" })),
        [r"\\.\pipe\x"]
    );
    // Not a path argument, a WSL share, a drive, a remote URL: nothing to refuse.
    for arguments in [
        json!({ "name": r"\\attacker\share" }),
        json!({ "path": r"\\wsl.localhost\Ubuntu\home" }),
        json!({ "path": r"\\wsl$\Debian" }),
        json!({ "path": r"Z:\mapped" }),
        json!({ "path": "sftp://box/home" }),
        json!({ "paths": [], "panel": "left" }),
    ] {
        assert!(
            named("list_dir", arguments.clone()).is_empty(),
            "{arguments}"
        );
    }
}

/// RC-120-24: the names of entries a tool joins onto its folder are judged like paths - a share
/// named as one would take the folder's place.
#[test]
fn a_name_that_is_a_share_is_judged_too() {
    for (tool, arguments) in [
        (
            "multi_rename_apply",
            json!({ "names": ["a.txt"], "new_names": [r"\\attacker\share\a.txt"] }),
        ),
        (
            "files_checksum_create",
            json!({ "names": [r"\\attacker\share"], "algorithm": "sha256" }),
        ),
        (
            "files_checksum_create",
            json!({ "names": ["a"], "algorithm": "sha256", "file_name": "//attacker/share/x" }),
        ),
        (
            "files_combine",
            json!({ "path": "a.001", "target_name": r"\\attacker\share\a" }),
        ),
        (
            "archives_delete",
            json!({ "entries": [r"\\attacker\share"] }),
        ),
    ] {
        assert_eq!(
            named(tool, arguments.clone()).len(),
            1,
            "{tool}: {arguments}"
        );
    }
    let plain = json!({ "names": ["a.txt", "b.txt"], "new_names": ["c.txt", "d.txt"] });
    assert!(named("multi_rename_apply", plain).is_empty());
}

/// The text arguments that name nothing on this machine, each with why (RC-120-24): what
/// [`every_text_argument_is_a_path_a_name_or_said_not_to_be`] holds every tool to. A new tool's
/// `folder: String` fails it until the name is in `PATH_ARGUMENTS` or here.
const NOT_PATHS: &[(&str, &str)] = &[
    ("agent_fingerprint", "an SSH agent key's fingerprint"),
    ("by_field", "a content plugin's field"),
    ("changed_at", "a moment"),
    (
        "clipboard",
        "text for new names, judged as the new name it builds",
    ),
    (
        "code",
        "Code Mode's program; each call it makes passes this gate",
    ),
    ("command", "a command line run on an SSH server"),
    ("comment", "a file comment's text"),
    ("confirmation", "a confirmation code"),
    ("contains", "text the error log is filtered by"),
    ("created", "a moment"),
    ("cursor", "a page's cursor"),
    ("date_format", "a date format"),
    ("distro", "a WSL distribution's name"),
    ("drive", "a drive as drives_list names it, looked up there"),
    (
        "expected_names",
        "new names a preview showed, only compared with those built now",
    ),
    ("extension_mask", "a rename mask"),
    ("field", "a content plugin's field"),
    ("fields", "content plugins' fields"),
    ("filter", "text a list is filtered by"),
    (
        "format",
        "an archive format by name, a built-in or a plugin's",
    ),
    ("host", "a server's host name"),
    ("hosts", "host names of an SSH config"),
    ("id", "a plugin's or a theme's id"),
    ("key", "a setting's key; a path setting's value is judged"),
    ("mask", "a file name mask"),
    ("masks", "file name masks"),
    ("mode", "Unix permissions"),
    ("modified", "a moment"),
    (
        "name",
        "a stored item's name, a search's name mask or an entry looked up in a listing",
    ),
    ("name_mask", "a rename mask"),
    ("new_name", "a preset's or a saved filter's new name"),
    ("notes", "a connection's notes"),
    ("only", "names of an import file's entries"),
    ("opened_at", "a moment"),
    ("pattern", "a panel filter"),
    ("query", "text a secret source is searched for"),
    ("rename_mask", "a target mask, judged as the name it builds"),
    ("save_as", "a saved search's name"),
    ("saved", "a saved search's name, expanded before"),
    ("shell", "a shell profile's id"),
    ("source", "a secret source's id"),
    ("start_directory", "a folder on the connection's server"),
    ("stdin", "input for a command on an SSH server"),
    ("table", "a retention table's name"),
    (
        "text",
        "text typed into a terminal, or names matched against a panel's entries",
    ),
    ("theme_dark", "a theme's id"),
    ("theme_light", "a theme's id"),
    ("time_format", "a time format"),
    ("title", "a tab's title"),
    ("totp_prompt", "the prompt a one-time code answers"),
    ("username", "a login name"),
];

/// RC-120-24: every text argument of every tool - a string or a list of them, a fixed set of
/// values aside - is judged as a path or a name, or is listed in [`NOT_PATHS`] with a reason.
/// The gates judge the top level; what lies below it is the tool's.
#[test]
fn every_text_argument_is_a_path_a_name_or_said_not_to_be() {
    let mut unjudged = Vec::new();
    for tool in RcMcpServer::router().list_all() {
        let schema = Value::Object((*tool.input_schema).clone());
        let Some(properties) = schema["properties"].as_object() else {
            continue;
        };
        for (name, property) in properties {
            let name = name.as_str();
            let known = PATH_ARGUMENTS.contains(&name)
                || NAME_ARGUMENTS.contains(&name)
                || NOT_PATHS.iter().any(|(not, _)| *not == name);
            if !known && takes_text(&schema, property) {
                unjudged.push(format!("{}.{name}", tool.name));
            }
        }
    }
    assert!(
        unjudged.is_empty(),
        "text arguments neither judged as a path or a name nor in NOT_PATHS: {unjudged:?}"
    );
    for (name, reason) in NOT_PATHS {
        assert!(!reason.is_empty(), "{name}: a reason");
        assert!(!PATH_ARGUMENTS.contains(name), "{name}: judged after all");
        assert!(!NAME_ARGUMENTS.contains(name), "{name}: judged after all");
    }
}

/// Whether `property` of `schema` takes free text: a string without a fixed set of values, or a
/// list of them, in any of its forms; a `$ref` is read from the schema's `$defs`.
fn takes_text(schema: &Value, property: &Value) -> bool {
    if let Some(reference) = property.get("$ref").and_then(Value::as_str) {
        let name = reference.trim_start_matches("#/$defs/");
        return schema["$defs"]
            .get(name)
            .is_some_and(|definition| takes_text(schema, definition));
    }
    if property.get("enum").is_some() || property.get("const").is_some() {
        return false;
    }
    let types: Vec<&str> = match property.get("type") {
        Some(Value::String(one)) => vec![one.as_str()],
        Some(Value::Array(many)) => many.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    if types.contains(&"string") {
        return true;
    }
    if types.contains(&"array")
        && property
            .get("items")
            .is_some_and(|items| takes_text(schema, items))
    {
        return true;
    }
    ["anyOf", "oneOf", "allOf"].iter().any(|key| {
        property
            .get(*key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .any(|form| takes_text(schema, form))
    })
}

#[test]
fn a_start_folder_setting_is_a_path_and_another_setting_is_not() {
    let start = json!({ "key": "folders.left_start", "value": r"\\attacker\share" });
    assert_eq!(named("settings_set", start), [r"\\attacker\share"]);
    let theme = json!({ "key": "appearance.theme", "value": r"\\attacker\share" });
    assert!(named("settings_set", theme).is_empty());
    let other_tool = json!({ "key": "folders.left_start", "value": r"\\attacker\share" });
    assert!(named("settings_get", other_tool).is_empty());
}

fn network_drive(letter: &str, remote: Option<&str>) -> Drive {
    Drive {
        id: format!("{letter}:"),
        group: DriveGroup::Drives,
        kind: DriveKind::Network,
        label: format!("{letter}:"),
        root: Some(VfsPath::local(format!("{letter}:\\"))),
        state: DriveState::Unknown,
        volume: None,
        space: None,
        folder: Vec::new(),
        favourite: false,
        folder_buttons: Vec::new(),
        terminal: false,
        remote: remote.map(str::to_owned),
    }
}

#[test]
fn a_share_passes_only_when_a_network_drive_is_mapped_to_it() {
    let drives = [
        network_drive("Y", None),
        network_drive("Z", Some(r"\\FileServer\Team\")),
    ];
    assert!(mapped(r"\\fileserver\team", &drives));
    assert!(!mapped(r"\\fileserver\other", &drives));
    assert!(!mapped(r"\\attacker\share", &drives));
    let mut fixed = network_drive("X", Some(r"\\attacker\share"));
    fixed.kind = DriveKind::Fixed;
    assert!(!mapped(r"\\attacker\share", &[fixed]));
    assert_eq!(
        network_path(r"\\FileServer\Team\docs"),
        Some(NetworkPath::Share(r"\\FileServer\Team".to_owned()))
    );
}

/// Only a share needs the drives: a device or NT path is refused without listing them, so the
/// gate does not dispatch `ListDrives` for it (RC-080-54).
#[test]
fn only_a_share_waits_for_the_drives() {
    let pipe = network_arguments("terminal_open", &object(json!({ "cwd": r"\\.\pipe\x" })));
    assert_eq!(refused_whatever_is_mapped(&pipe), Some(r"\\.\pipe\x"));
    let share = network_arguments("list_dir", &object(json!({ "path": r"\\attacker\share" })));
    assert_eq!(refused_whatever_is_mapped(&share), None);
    let both = network_arguments(
        "ops_copy",
        &object(json!({ "sources": [r"\\fileserver\team\a", r"\\?\GLOBALROOT\x"] })),
    );
    assert_eq!(refused_whatever_is_mapped(&both), Some(r"\\?\GLOBALROOT\x"));
}

struct Setup {
    _dir: TempDir,
    client: RunningService<RoleClient, ()>,
}

async fn setup() -> Setup {
    let built = Fixture::new().build().await;
    let client = built.client().await;
    Setup {
        _dir: built.root,
        client,
    }
}

/// The error code of a call, or `None` when it succeeded.
async fn code(setup: &Setup, tool: &str, arguments: Value) -> Option<String> {
    let result = setup
        .client
        .call_tool(CallToolRequestParams::new(tool.to_owned()).with_arguments(object(arguments)))
        .await
        .expect("call");
    if result.is_error != Some(true) {
        return None;
    }
    let text = result
        .content
        .first()
        .and_then(|content| content.as_text())
        .map(|text| text.text.clone())
        .expect("text");
    let body: Value = serde_json::from_str(&text).expect("json");
    body["code"].as_str().map(str::to_owned)
}

#[tokio::test]
async fn list_dir_navigate_search_and_the_start_folder_refuse_a_share() {
    let setup = setup().await;
    for (tool, arguments) in [
        ("list_dir", json!({ "path": r"\\attacker\share" })),
        ("navigate", json!({ "path": r"\\attacker\share\x" })),
        ("navigate", json!({ "path": "//attacker/share" })),
        ("files_search", json!({ "paths": [r"\\attacker\share"] })),
        (
            "settings_set",
            json!({ "key": "folders.left_start", "value": r"\\attacker\share" }),
        ),
    ] {
        assert_eq!(
            code(&setup, tool, arguments.clone()).await.as_deref(),
            Some("network_path"),
            "{tool} {arguments}"
        );
    }
}

#[tokio::test]
async fn a_wsl_share_and_a_local_folder_are_not_refused() {
    let setup = setup().await;
    // Not found off Windows, but never refused as a share.
    for path in [r"\\wsl.localhost\Ubuntu\home", r"\\wsl$\Debian"] {
        for tool in ["list_dir", "navigate"] {
            let answer = code(&setup, tool, json!({ "path": path })).await;
            assert_ne!(answer.as_deref(), Some("network_path"), "{tool} {path}");
        }
    }
    assert_eq!(code(&setup, "list_dir", json!({ "path": "." })).await, None);
    assert_eq!(
        code(
            &setup,
            "settings_set",
            json!({ "key": "folders.left_start", "value": "" })
        )
        .await,
        None
    );
}

/// A folder of this machine, absolute on every platform.
fn here() -> String {
    std::env::temp_dir().display().to_string()
}

/// A workspace whose left panel has the tab `tab` and, with `cwd`, a terminal starting there.
fn workspace(tab: &str, cwd: Option<&str>) -> Value {
    let location = |path: &str| json!({ "location": { "backend": "local", "path": path } });
    let mut spec = json!({
        "version": 1,
        "active": "left",
        "left": { "tabs": [location(&here()), location(tab)], "active_tab": 0 },
        "right": { "tabs": [location(&here())], "active_tab": 0 }
    });
    if let Some(cwd) = cwd {
        spec["right"]["terminal"] = json!({ "kind": "local", "cwd": cwd });
    }
    spec
}

/// RC-110-21: the folders of a workspace lie below the top level of the call, and are judged.
#[test]
fn a_workspace_spec_is_judged_by_its_tabs_and_start_folders() {
    for tool in ["workspaces_create", "workspaces_update"] {
        assert_eq!(
            named(
                tool,
                json!({ "id": 1, "spec": workspace(r"\\attacker\share", None) })
            ),
            [r"\\attacker\share"],
            "{tool}"
        );
        assert_eq!(
            named(
                tool,
                json!({ "id": 1, "spec": workspace(&here(), Some("//attacker/share/x")) })
            ),
            ["//attacker/share/x"],
            "{tool}"
        );
        // A WSL share, a drive and a folder of this machine stay.
        let wsl = workspace(r"\\wsl.localhost\Ubuntu\home", Some(r"Z:\mapped"));
        assert!(named(tool, json!({ "id": 1, "spec": wsl })).is_empty());
    }
    // A tab on a server is the server's path; another tool's spec is not a workspace.
    let mut remote = workspace(&here(), None);
    remote["left"]["tabs"][1]["location"] =
        json!({ "backend": { "sftp": { "connection_id": 4 } }, "path": "//var/www" });
    assert!(named("workspaces_create", json!({ "spec": remote })).is_empty());
    let share = workspace("//attacker/share", None);
    assert!(named("column_sets_create", json!({ "spec": share })).is_empty());
}

#[tokio::test]
async fn a_workspace_with_a_share_is_refused_from_an_agent_and_kept_from_the_window() {
    let built = Fixture::new().build().await;
    let setup = Setup {
        client: built.client().await,
        _dir: built.root,
    };
    let engine = built.engine;
    // From the window: the person's own share, saved as before.
    let spec = WorkspaceSpec::from_value(workspace("//fileserver/team/docs", None)).expect("reads");
    engine
        .dispatch(Command::CreateWorkspace(CreateWorkspaceRequest {
            name: "Team".to_owned(),
            spec,
            theme_light: None,
            theme_dark: None,
        }))
        .await
        .expect("the window saves a workspace on a share");
    let listed = engine
        .dispatch(Command::ListWorkspaces {})
        .await
        .expect("lists");
    let listed = serde_json::to_value(&listed).expect("json");
    let id = listed["workspaces"][0]["id"].as_i64().expect("an id");
    // From an agent: a tab and a start folder, in a new workspace and in a stored one.
    for spec in [
        workspace("//attacker/share/x", None),
        workspace(r"\\attacker\share", None),
        workspace(&here(), Some("//attacker/share")),
        workspace(&here(), Some(r"\\.\pipe\x")),
    ] {
        for (tool, arguments) in [
            ("workspaces_create", json!({ "name": "Bait", "spec": spec })),
            ("workspaces_update", json!({ "id": id, "spec": spec })),
        ] {
            assert_eq!(
                code(&setup, tool, arguments.clone()).await.as_deref(),
                Some("network_path"),
                "{tool} {arguments}"
            );
        }
    }
    // Nothing was saved, and a workspace without a share still is.
    let listed = engine
        .dispatch(Command::ListWorkspaces {})
        .await
        .expect("lists");
    let listed = serde_json::to_value(&listed).expect("json");
    assert_eq!(listed["workspaces"].as_array().map(Vec::len), Some(1));
    assert_eq!(
        listed["workspaces"][0]["spec"]["left"]["tabs"][1]["location"]["path"],
        "//fileserver/team/docs"
    );
    let plain = workspace(&here(), Some(&here()));
    assert_eq!(
        code(
            &setup,
            "workspaces_update",
            json!({ "id": id, "spec": plain })
        )
        .await,
        None
    );
}
