use std::{collections::HashMap, sync::Arc};

use rc_engine::CommandClass;
use rmcp::model::Tool;
use serde_json::{Value, json};

use super::{describe, signature};

fn tool(name: &str, description: &str, schema: Value) -> Tool {
    let schema = schema.as_object().cloned().expect("object");
    Tool::new(name.to_owned(), description.to_owned(), Arc::new(schema))
}

#[test]
fn a_signature_is_compact() {
    let checksum = tool(
        "files_checksum",
        "The digest of one or more files. More text here.",
        json!({
            "$defs": { "AlgorithmArg": { "enum": ["md5", "sha256"], "type": "string" },
                       "PanelArg": { "enum": ["left", "right"], "type": "string" } },
            "properties": {
                "algorithm": { "$ref": "#/$defs/AlgorithmArg" },
                "panel": { "anyOf": [{ "$ref": "#/$defs/PanelArg" }, { "type": "null" }] },
                "paths": { "items": { "type": "string" }, "type": "array" },
                "limit": { "type": ["integer", "null"] },
                "confirmation": { "type": ["string", "null"] },
                "content": { "type": "object", "properties": { "text": { "type": "string" } },
                             "required": ["text"] }
            },
            "required": ["paths", "algorithm"],
            "type": "object"
        }),
    );
    assert_eq!(
        signature(&checksum),
        "files_checksum({algorithm: \"md5\"|\"sha256\", content?: {text: string}, limit?: int, \
         panel?: \"left\"|\"right\", paths: string[]}) - The digest of one or more files"
    );
    let bare = tool(
        "app_about",
        "About rCommander",
        json!({ "type": "object", "properties": {} }),
    );
    assert_eq!(signature(&bare), "app_about() - About rCommander");
}

#[test]
fn a_long_first_sentence_is_cut() {
    let long = "word ".repeat(60);
    let line = signature(&tool("x", &long, json!({ "type": "object" })));
    assert!(line.ends_with("..."), "{line}");
    assert!(line.chars().count() < 160, "{line}");
}

#[test]
fn only_read_tools_but_code_execute_are_described() {
    let tools = vec![
        tool("list_dir", "List.", json!({ "type": "object" })),
        tool("ops_mkdir", "Make.", json!({ "type": "object" })),
        tool("code_execute", "Run.", json!({ "type": "object" })),
        tool("unclassified", "None.", json!({ "type": "object" })),
    ];
    let classes = HashMap::from([
        ("list_dir".to_owned(), CommandClass::Read),
        ("ops_mkdir".to_owned(), CommandClass::Write),
        ("code_execute".to_owned(), CommandClass::Read),
    ]);
    let described = describe(&tools, &classes);
    assert_eq!(described["tools"], json!(["list_dir() - List"]));
    assert!(
        described["usage"]
            .as_str()
            .is_some_and(|usage| usage.contains("rc.call"))
    );
}
