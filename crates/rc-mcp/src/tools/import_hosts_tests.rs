//! RC-120-89: an import that would save new hosts asks, naming them; a preview and an import of
//! hosts already saved do not.

use std::{fs, path::PathBuf};

use rc_engine::{ConnectionDraft, ImportStatus, Outcome, SshConfigReport};
use serde_json::json;

use super::{imported_hosts, written_hosts};
use crate::test_support::{Fixture, call};

const RDM: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../rc-engine/tests/fixtures/rdm/sample.rdm"
);
const TC: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../rc-engine/tests/fixtures/total_commander"
);

#[tokio::test]
async fn an_import_of_new_hosts_asks_and_names_them() {
    let fixture = Fixture::new().with_codes();
    let export = fixture.root().join("export.rdm");
    fs::copy(RDM, &export).expect("fixture");
    let wincmd = fixture.root().join("wincmd.ini");
    fs::copy(PathBuf::from(TC).join("wincmd_ansi.ini"), &wincmd).expect("wincmd");
    fs::copy(
        PathBuf::from(TC).join("wcx_ftp.ini"),
        fixture.root().join("wcx_ftp.ini"),
    )
    .expect("wcx_ftp");
    let built = fixture.build().await;
    let client = built.client().await;
    let export = export.display().to_string();
    let wincmd = wincmd.display().to_string();
    for (tool, arguments, host) in [
        (
            "import_remote_desktop_manager",
            json!({ "path": export }),
            "build.example.test",
        ),
        (
            "import_total_commander",
            json!({ "wincmd_ini": wincmd, "tabs": false, "hotlist": false }),
            "ftp.example.com:21",
        ),
    ] {
        let preview = call(&client, tool, arguments.clone()).await;
        assert_eq!(preview["dry_run"], true, "{tool}: {preview}");
        let mut import = arguments;
        import["dry_run"] = json!(false);
        let asked = call(&client, tool, import).await;
        assert_eq!(asked["confirmation_required"], true, "{tool}: {asked}");
        let shown = asked["arguments"]
            .as_array()
            .and_then(|shown| shown.iter().find(|shown| shown["name"] == "remote_host"))
            .and_then(|shown| shown["value"].as_str())
            .unwrap_or_else(|| panic!("the hosts: {asked}"));
        assert!(shown.contains("new servers: "), "{shown}");
        assert!(shown.contains(host), "{shown}");
    }
    let tree = call(&client, "connections_list", json!({})).await;
    assert_eq!(tree["total"], 0, "nothing imported yet: {tree}");
}

#[tokio::test]
async fn an_import_of_known_hosts_only_does_not_ask() {
    let fixture = Fixture::new();
    let export = fixture.root().join("export.rdm");
    fs::copy(RDM, &export).expect("fixture");
    let built = fixture.build().await;
    let arguments = json!({ "path": export.display().to_string(), "dry_run": false });
    let hosts = || {
        imported_hosts(
            &built.engine,
            &built.db,
            "import_remote_desktop_manager",
            arguments.as_object(),
        )
    };
    let named = hosts().await.expect("new hosts");
    let (_, list) = named.split_once(": ").expect("several hosts");
    for (index, address) in list.split(", ").enumerate() {
        let (host, port) = address.rsplit_once(':').expect("host:port");
        let mut draft = ConnectionDraft::new(format!("known {index}"), host);
        draft.port = Some(port.parse().expect("a port"));
        built
            .db
            .create_connection(None, &draft)
            .await
            .expect("the person saved it");
    }
    assert_eq!(hosts().await, None);
}

/// Only what the import would write counts, at the port it gets.
#[test]
fn a_host_not_written_is_not_named() {
    let row = |host: &str, port: Option<u16>, selected: bool, status: ImportStatus| {
        let mut row = json!({
            "alias": host, "host": host, "port": port, "user": null, "identity_files": [],
            "proxy_jump": null, "ignored_options": [], "file": "config", "line": 1,
            "selected": selected,
        });
        let status = serde_json::to_value(status).expect("serializes");
        for (name, value) in status.as_object().expect("an object") {
            row[name] = value.clone();
        }
        row
    };
    let id = rc_engine::ConnectionId(1);
    let hosts = [
        row("new", None, true, ImportStatus::New),
        row("moved", Some(2222), true, ImportStatus::Update { id }),
        row("left out", None, false, ImportStatus::New),
        row("same", None, true, ImportStatus::Unchanged { id }),
    ];
    let hosts = hosts
        .into_iter()
        .map(|row| serde_json::from_value(row).expect("a row"))
        .collect();
    let report = SshConfigReport {
        path: "config".to_owned(),
        dry_run: true,
        folder_id: None,
        folder_created: false,
        hosts,
        skipped: Vec::new(),
        warnings: Vec::new(),
    };
    assert_eq!(
        written_hosts(Outcome::SshConfigImported(report)),
        [("new".to_owned(), 22), ("moved".to_owned(), 2222)]
    );
}
