//! What `code_api` answers: every `Read` tool a program can call, one compact line each, written
//! from the router's own schemas and descriptions when it is called - nothing kept by hand, so
//! it cannot drift from the tools.
//!
//! A line is `name({arg: type, optional?: type}) - the description's first sentence`. A type is
//! `string`, `int`, `number`, `bool`, `T[]`, a union of literals (`"left"|"right"`) or of types,
//! an object's own fields one level deep, and `any` where the schema says nothing.

use std::collections::HashMap;

use rc_engine::CommandClass;
use rmcp::model::Tool;
use serde_json::{Map, Value, json};

use super::EXECUTE_TOOL;
use crate::confirm::CODE_ARGUMENT;

/// The most characters of a tool's summary.
const SUMMARY_MAX_CHARS: usize = 140;

/// How a program calls a tool, as `code_api` says it first.
const USAGE: &str = "In code_execute: `const answer = await rc.call(\"<tool>\", {<arguments>});` \
answers the tool's JSON as a direct call does, or throws an Error with .code and .message. \
`input` is code_execute's input. Only the tools below can be called; `?` marks an optional \
argument.";

/// The answer of `code_api`: how to call, and the signature of every `Read` tool of `tools`.
pub(crate) fn describe(tools: &[Tool], classes: &HashMap<String, CommandClass>) -> Value {
    let mut lines: Vec<String> = tools
        .iter()
        .filter(|tool| {
            tool.name != EXECUTE_TOOL
                && classes.get(tool.name.as_ref()) == Some(&CommandClass::Read)
        })
        .map(signature)
        .collect();
    lines.sort();
    json!({ "usage": USAGE, "tools": lines })
}

/// One tool's line.
pub(crate) fn signature(tool: &Tool) -> String {
    let schema = tool.input_schema.as_ref();
    let required: Vec<&str> = schema
        .get("required")
        .and_then(Value::as_array)
        .map(|names| names.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let arguments = fields(schema, schema, &required, 0);
    let summary = tool.description.as_deref().map(summary).unwrap_or_default();
    format!("{}({arguments}) - {summary}", tool.name)
}

/// The fields of an object schema as `{name: type, other?: type}`; empty without any.
fn fields(
    object: &Map<String, Value>,
    root: &Map<String, Value>,
    required: &[&str],
    depth: usize,
) -> String {
    let Some(properties) = object.get("properties").and_then(Value::as_object) else {
        return String::new();
    };
    let shown: Vec<String> = properties
        .iter()
        .filter(|(name, _)| name.as_str() != CODE_ARGUMENT)
        .map(|(name, schema)| {
            let optional = if required.contains(&name.as_str()) {
                ""
            } else {
                "?"
            };
            format!("{name}{optional}: {}", type_of(schema, root, depth))
        })
        .collect();
    if shown.is_empty() {
        String::new()
    } else {
        format!("{{{}}}", shown.join(", "))
    }
}

/// A schema's type, compact; `depth` keeps nested objects to one level.
fn type_of(schema: &Value, root: &Map<String, Value>, depth: usize) -> String {
    let Some(schema) = schema.as_object() else {
        return "any".to_owned();
    };
    if let Some(target) = schema.get("$ref").and_then(Value::as_str) {
        let name = target.rsplit('/').next().unwrap_or(target);
        return match root.get("$defs").and_then(|defs| defs.get(name)) {
            Some(found) if depth < 2 => type_of(found, root, depth + 1),
            _ => name.to_owned(),
        };
    }
    if let Some(values) = schema.get("enum").and_then(Value::as_array) {
        return union(values.iter().map(Value::to_string));
    }
    if let Some(value) = schema.get("const") {
        return value.to_string();
    }
    for key in ["anyOf", "oneOf"] {
        if let Some(options) = schema.get(key).and_then(Value::as_array) {
            return union(
                options
                    .iter()
                    .filter(|option| option.get("type").and_then(Value::as_str) != Some("null"))
                    .map(|option| type_of(option, root, depth)),
            );
        }
    }
    let kinds: Vec<&str> = match schema.get("type") {
        Some(Value::String(kind)) => vec![kind.as_str()],
        Some(Value::Array(kinds)) => kinds
            .iter()
            .filter_map(Value::as_str)
            .filter(|kind| *kind != "null")
            .collect(),
        _ => Vec::new(),
    };
    union(kinds.into_iter().map(|kind| match kind {
        "string" => "string".to_owned(),
        "integer" => "int".to_owned(),
        "number" => "number".to_owned(),
        "boolean" => "bool".to_owned(),
        "array" => match schema.get("items") {
            Some(items) => format!("{}[]", type_of(items, root, depth)),
            None => "any[]".to_owned(),
        },
        "object" if depth < 2 => {
            let required: Vec<&str> = schema
                .get("required")
                .and_then(Value::as_array)
                .map(|names| names.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let shown = fields(schema, root, &required, depth + 1);
            if shown.is_empty() {
                "object".to_owned()
            } else {
                shown
            }
        }
        other => other.to_owned(),
    }))
}

/// `parts` as a union, `any` for none.
fn union(parts: impl Iterator<Item = String>) -> String {
    let mut seen: Vec<String> = Vec::new();
    for part in parts {
        if !seen.contains(&part) {
            seen.push(part);
        }
    }
    if seen.is_empty() {
        "any".to_owned()
    } else {
        seen.join("|")
    }
}

/// A description's first sentence, at most [`SUMMARY_MAX_CHARS`] characters.
fn summary(description: &str) -> String {
    let first = description
        .split_once(". ")
        .map_or(description, |(first, _)| first)
        .trim_end_matches('.');
    if first.chars().count() <= SUMMARY_MAX_CHARS {
        return first.to_owned();
    }
    let cut: String = first.chars().take(SUMMARY_MAX_CHARS - 3).collect();
    format!("{}...", cut.trim_end())
}

#[cfg(test)]
#[path = "api_tests.rs"]
mod tests;
