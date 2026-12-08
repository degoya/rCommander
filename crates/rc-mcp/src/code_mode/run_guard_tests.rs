//! The guards hold inside a program exactly as outside (RC-120-10): every call of the write
//! guard's acceptance list and of the read guard's is refused inside a program as it is when
//! called directly - in stage 1 the write tools before that, with `code_mode_read_only` - and
//! nothing is written.

use std::fs;

use rc_db::{DB_FILE, Db};
use rc_engine::settings::MCP_CODE_MODE_KEY;
use serde_json::{Value, json};

use crate::test_support::{Fixture, call, connect, write_guard_calls};

/// The Startup folder of a Windows user, below a test's root.
const STARTUP: &str = "AppData/Roaming/Microsoft/Windows/Start Menu/Programs/Startup";

/// The read guard's refusals: tools that read, aimed at keys, credentials and the server's own
/// files (`files_read_tests`, `checksum_tests`).
fn read_guard_calls() -> Vec<(&'static str, Value)> {
    vec![
        ("files_read_text", json!({ "path": "home/.ssh/id_ed25519" })),
        ("files_read_hex", json!({ "path": "home/.ssh/id_ed25519" })),
        ("files_read_text", json!({ "path": ".env" })),
        ("files_read_text", json!({ "path": "mcp-instance.json" })),
        ("files_read_hex", json!({ "path": "rcommander.db-wal" })),
        ("files_read_text", json!({ "path": "keys/server.KEY" })),
        (
            "files_checksum",
            json!({ "paths": ["home/.ssh/id_ed25519"], "algorithm": "sha256" }),
        ),
        (
            "files_checksum_verify",
            json!({ "path": "home/.ssh/id_ed25519" }),
        ),
    ]
}

/// Calls every `[tool, args]` of `input` and answers each one's error code, `ok` for none.
const EACH_CODE: &str = "const codes = [];\n\
    for (const [tool, args] of input) {\n\
      try { await rc.call(tool, args); codes.push('ok'); }\n\
      catch (e) { codes.push(e.code); }\n\
    }\n\
    return codes;";

#[tokio::test]
async fn a_program_is_refused_what_a_direct_call_is() {
    let fixture = Fixture::new();
    let root = fixture.root().to_path_buf();
    let at = |rel: &str| root.join(rel);
    for dir in ["data", "home/.ssh", STARTUP, "out"] {
        fs::create_dir_all(at(dir)).expect("mkdir");
    }
    fs::write(at("a.txt"), b"a").expect("write");
    fs::write(at("p.001"), b"p").expect("write");
    fs::write(at("home/.ssh/id_ed25519"), b"key").expect("write");
    fs::write(at(".env"), b"API_TOKEN=x\n").expect("write");
    let db = Db::open(at("data").join(DB_FILE)).await.expect("db");
    let built = fixture.with_db(db).build().await;
    built
        .db
        .set(MCP_CODE_MODE_KEY, &true)
        .await
        .expect("switched on");
    let client = connect(&built.context).await;

    let mut writes = Vec::new();
    for (folder, file) in [
        ("out/rcommander.db.restore", "out/rcommander.db.restore"),
        ("data", "data/x.zip"),
        (STARTUP, &format!("{STARTUP}/run.lnk")),
        ("home/.ssh", "home/.ssh/authorized_keys"),
    ] {
        writes.extend(write_guard_calls(folder, file));
    }
    let reads = read_guard_calls();
    let direct_codes = async |calls: &[(&str, Value)]| {
        let mut codes = Vec::new();
        for (tool, arguments) in calls {
            let answer = call(&client, tool, arguments.clone()).await;
            codes.push(answer["code"].as_str().unwrap_or("ok").to_owned());
        }
        codes
    };
    let program_codes = async |calls: &[(&str, Value)]| {
        let input: Vec<Value> = calls
            .iter()
            .map(|(tool, args)| json!([tool, args]))
            .collect();
        let answer = call(
            &client,
            "code_execute",
            json!({ "code": EACH_CODE, "input": input }),
        )
        .await;
        let codes: Vec<String> = answer["result"]
            .as_array()
            .unwrap_or_else(|| panic!("a result: {answer}"))
            .iter()
            .map(|code| code.as_str().unwrap_or_default().to_owned())
            .collect();
        codes
    };

    // The write guard: refused directly; inside a program refused before it, read-only.
    let direct = direct_codes(&writes).await;
    let inside = program_codes(&writes).await;
    assert_eq!(direct.len(), writes.len());
    for ((tool, arguments), (direct, inside)) in writes.iter().zip(direct.iter().zip(&inside)) {
        assert!(
            ["protected_target", "sensitive_path"].contains(&direct.as_str()),
            "{tool} {arguments} directly: {direct}"
        );
        assert_eq!(inside, "code_mode_read_only", "{tool} {arguments}");
    }
    // The read guard: the same refusal both ways.
    let direct = direct_codes(&reads).await;
    let inside = program_codes(&reads).await;
    assert_eq!(direct, inside);
    assert!(
        direct.iter().all(|code| code == "sensitive_path"),
        "{direct:?}"
    );

    assert!(built.engine.ops().jobs().is_empty(), "no job was queued");
    assert!(!at("out/rcommander.db.restore").exists());
    assert!(at("a.txt").is_file(), "nothing was moved");
    assert_eq!(
        fs::read_dir(at(STARTUP)).expect("startup").count(),
        0,
        "nothing landed in Startup"
    );
}
