//! No control draws the `&` that marks an access key in `locales/en.json` (RC-130-109). What reads the
//! mark is `theme::layout`'s (`check`, `caption`, the buttons) and `Marked::parse`; rCubes' own
//! constructors ([`RAW`]) and the plain texts ([`TEXTS`]) draw a text as it stands. So none of them gets
//! a marked text, neither directly (`input::checkbox(t!("key"), ..)`) nor through a name bound to one in
//! the same function. A text that comes from further away is seen only when a test draws it
//! (`app/mark_probe.rs`).

use std::{collections::BTreeSet, path::Path};

use crate::scan::{bound_name, calls, code_only, line_of};
use crate::{files_with, relative, workspace_root};

/// rCubes' controls, whose label is a plain one unless it went through `Marked::parse`.
const RAW: &[&str] = &[
    "input::checkbox(",
    "input::radio(",
    "input::button(",
    "input::field(",
];
/// What draws a text without reading it.
const TEXTS: &[&str] = &[
    "text(",
    "label(",
    "line(",
    "sized(",
    "fit::prose(",
    "fit::tip(",
];
/// A text by its key.
const KEY: &str = "t!(";

/// Whether `text` marks an access key: an `&` before a letter or a digit, `&&` is an ampersand.
fn is_marked(text: &str) -> bool {
    let rest = text.replace("&&", "");
    let mut after = rest.split('&').skip(1);
    after.any(|after| after.starts_with(char::is_alphanumeric))
}

/// The key that the `t!(` at `at` names, read from the source with its texts.
fn key_at(source: &str, at: usize) -> Option<&str> {
    let named = source.get(at + KEY.len()..)?.trim_start();
    named.strip_prefix('"')?.split('"').next()
}

/// The text the first argument at `at` is: its key, given there or by the last binding of its name
/// above it in the same function.
fn key_of<'s>(source: &'s str, code: &str, at: usize) -> Option<&'s str> {
    let argument = code[at..].trim_start_matches(|c: char| c.is_whitespace() || "&*".contains(c));
    let from = code.len() - argument.len();
    if argument.starts_with(KEY) {
        return key_at(source, from);
    }
    let end = argument.find(|c: char| !c.is_alphanumeric() && c != '_')?;
    let (name, after) = argument.split_at(end);
    if name.is_empty() || !after.trim_start().starts_with([',', ')']) {
        return None;
    }
    let above = &code[..at];
    let function = above.rfind("fn ").unwrap_or(0);
    let bound = above.rmatch_indices("let ").find_map(|(start, _)| {
        let to = start + above[start..].find('=')? + 1;
        let to = to + above[to..].find(|c: char| !c.is_whitespace())?;
        (start > function && bound_name(above, to) == Some(name)).then_some(to)
    })?;
    code[bound..]
        .starts_with(KEY)
        .then(|| key_at(source, bound))
        .flatten()
}

/// The places in `source` that draw a text of `marked` as it stands: the line, the call, the key.
fn drawn_raw(source: &str, marked: &BTreeSet<String>) -> Vec<(usize, String)> {
    // The scanner blanks a letter by a space, however many bytes it had.
    let source: String = source
        .chars()
        .map(|c| if c.is_ascii() { c } else { ' ' })
        .collect();
    let code = code_only(&source);
    let mut found = Vec::new();
    for call in RAW.iter().chain(TEXTS) {
        for at in calls(&code, call) {
            let key = key_of(&source, &code, at + call.len());
            if let Some(key) = key.filter(|key| marked.contains(*key)) {
                found.push((line_of(&code, at), format!("{call}{key}")));
            }
        }
    }
    found
}

/// The keys of `en.json` whose text marks an access key.
fn marked_keys(root: &Path) -> BTreeSet<String> {
    let path = root.join("crates/rcommander/locales/en.json");
    let text = std::fs::read_to_string(path).expect("the English catalogue");
    let texts: std::collections::BTreeMap<String, String> =
        serde_json::from_str(&text).expect("the catalogue parses");
    let marked = texts.into_iter().filter(|(_, text)| is_marked(text));
    marked.map(|(key, _)| key).collect()
}

#[test]
fn no_control_draws_the_mark_of_an_access_key() {
    let root = workspace_root();
    let marked = marked_keys(&root);
    assert!(marked.len() > 100, "only {} marked texts", marked.len());
    let mut files = Vec::new();
    files_with(&root.join("crates/rcommander/src"), &[".rs"], &mut files);
    let mut found = Vec::new();
    for file in files {
        let name = relative(&root, &file);
        if name.ends_with("_tests.rs") {
            continue;
        }
        let source = std::fs::read_to_string(&file).expect("a source");
        for (line, what) in drawn_raw(&source, &marked) {
            found.push(format!("{name}:{line}: {what}"));
        }
    }
    assert!(
        found.is_empty(),
        "drawn with its `&`; take `layout::check`, `layout::caption` or `Marked::parse`:\n{}",
        found.join("\n")
    );
}

#[test]
fn the_lint_sees_a_marked_text_given_directly_or_by_name() {
    let marked = BTreeSet::from(["a.b".to_owned()]);
    let lines = |source: &str| -> Vec<usize> {
        let found = drawn_raw(source, &marked);
        found.into_iter().map(|(line, _)| line).collect()
    };
    assert_eq!(lines("fn f() { input::checkbox(\n t!(\"a.b\"), on) }"), [1]);
    let named = "fn f() {\n let label = t!(\"a.b\");\n let x = 1;\n input::radio(label, x) }";
    assert_eq!(lines(named), [4]);
    assert_eq!(lines("fn f() { fit::prose(t!(\"a.b\")) }"), [1]);
    for fine in [
        "fn f() { input::checkbox(Marked::parse(t!(\"a.b\")), on) }",
        "fn f() { layout::check(t!(\"a.b\"), on) }",
        "fn f() { input::checkbox(t!(\"a.c\"), on) }",
        "fn f() { let label = t!(\"a.b\"); }\nfn g(label: &str) { text(label) }",
        "fn f() { let label = t!(\"a.b\"); let label = shown(label); text(label) }",
        "// text(t!(\"a.b\"))",
    ] {
        assert!(lines(fine).is_empty(), "{fine}");
    }
}

#[test]
fn an_ampersand_of_its_own_is_no_mark() {
    assert!(is_marked("Upload changes &without asking"));
    assert!(is_marked("A && &b"));
    for text in ["Copy && move", "Name & size", "R&&D", "at the end &"] {
        assert!(!is_marked(text), "{text}");
    }
}
