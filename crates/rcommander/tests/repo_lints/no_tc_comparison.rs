//! Guards the owner's rule of RC-120-07: no text a user or an agent reads compares rCommander
//! with Total Commander. A feature is described on its own ("a mask such as *.txt;*.doc", not "a
//! Total Commander mask"); the name stays only where a feature reads that program's files or
//! formats - the import of `wincmd.ini` and `wcx_ftp.ini`, `.bar` files, `cm_` command names, the
//! split's `.crc` file. Read are the texts of `locales/en.json` (the translations follow it, the
//! `catalogues` lint holds them to its keys), the MCP tools' descriptions and parameter docs under
//! `crates/rc-mcp/src/tools/`, the server's `instructions.md`, and the command registry's
//! summaries, which the palette, the keyboard reference and the MCP coverage page show. A text
//! names the program when it holds `Total Commander` or `TC` as a word. Each list below says why
//! its texts may.

use std::path::Path;

use crate::{catalogues, files_with, relative, workspace_root};

/// Catalogue keys that may name Total Commander; a key ending in `.` or `_` covers every key it
/// starts.
const KEYS: &[(&str, &str)] = &[
    (
        "tc_import.",
        "the import reads Total Commander's wincmd.ini, wcx_ftp.ini and .bar commands",
    ),
    (
        "error.tc_ini_",
        "the import's errors name the file it reads",
    ),
    ("settings.import.total_commander", "the import's page"),
    ("menubar.import.total_commander", "the import's menu row"),
    (
        "button_bar.import_placeholder",
        "a .bar file is Total Commander's format",
    ),
    (
        "user_commands.help.internal",
        "an own command runs cm_ names",
    ),
];

/// MCP tools whose description may name Total Commander.
const TOOLS: &[(&str, &str)] = &[
    (
        "import_total_commander",
        "the import reads wincmd.ini and wcx_ftp.ini",
    ),
    (
        "files_split",
        "the .crc file is in the format Total Commander combines by",
    ),
    ("user_commands_list", "an internal row runs cm_ names"),
];

/// Files under `crates/rc-mcp/src/tools/` whose parameter docs may name Total Commander.
const DOC_FILES: &[(&str, &str)] = &[(
    "tc_import.rs",
    "the import's parameters say where Total Commander keeps wincmd.ini",
)];

/// Registry commands whose summary may name Total Commander.
const COMMANDS: &[(&str, &str)] = &[
    (
        "import.total_commander",
        "the import reads wincmd.ini and wcx_ftp.ini",
    ),
    (
        "import.total_commander_passwords",
        "the passwords the import found",
    ),
    (
        "button_bar.import",
        "a .bar file is Total Commander's format",
    ),
    (
        "button_bar.import_preview",
        "a .bar file is Total Commander's format",
    ),
    ("file.split", "the .crc file is in Total Commander's format"),
];

/// Whether `text` names Total Commander: the full name, or `TC` as a word of its own.
fn names_tc(text: &str) -> bool {
    if text.contains("Total Commander") {
        return true;
    }
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    text.match_indices("TC").any(|(at, _)| {
        !word(text[..at].chars().next_back()) && !word(text[at + 2..].chars().next())
    })
}

/// Whether `name` is on `list`, an entry ending in `.` or `_` covering every name it starts.
fn listed(list: &[(&str, &str)], name: &str) -> bool {
    list.iter().any(|(entry, _)| {
        name == *entry
            || ((entry.ends_with('.') || entry.ends_with('_')) && name.starts_with(entry))
    })
}

/// The texts of `texts`, as (name, text), that name Total Commander without leave of `list`.
fn faults(what: &str, list: &[(&str, &str)], texts: &[(String, String)]) -> Vec<String> {
    texts
        .iter()
        .filter(|(name, text)| names_tc(text) && !listed(list, name))
        .map(|(name, text)| format!("{what} {name}: {text}"))
        .collect()
}

/// The Rust string literal opening at `open` (its `"`), its text as written and the index after
/// its closing quote.
fn literal(source: &str, open: usize) -> Option<(String, usize)> {
    let bytes = source.as_bytes();
    let mut at = open + 1;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 2,
            b'"' => return Some((source[open + 1..at].to_owned(), at + 1)),
            _ => at += 1,
        }
    }
    None
}

/// The literal after each `marker` in `source`, with the index after it.
fn literals_after<'a>(
    source: &'a str,
    marker: &'a str,
) -> impl Iterator<Item = (String, usize)> + 'a {
    source
        .match_indices(marker)
        .filter_map(move |(at, _)| literal(source, at + marker.len() - 1))
}

/// The tool descriptions of a source under `tools/`, as (the tool's function, description).
fn descriptions(source: &str) -> Vec<(String, String)> {
    literals_after(source, "description = \"")
        .map(|(text, end)| {
            let rest = &source[end..];
            let tool = rest
                .find("fn ")
                .map(|at| {
                    rest[at + 3..]
                        .chars()
                        .take_while(|c| c.is_alphanumeric() || *c == '_')
                        .collect()
                })
                .unwrap_or_default();
            (tool, text)
        })
        .collect()
}

/// The `///` doc lines of `source`, as (`<file>:<line>`, text).
fn doc_lines(file: &str, source: &str) -> Vec<(String, String)> {
    source
        .lines()
        .enumerate()
        .filter_map(|(at, line)| {
            let text = line.trim_start().strip_prefix("///")?;
            Some((format!("{file}:{}", at + 1), text.to_owned()))
        })
        .collect()
}

/// The registry's summaries in `source`, as (command id, summary).
fn summaries(source: &str) -> Vec<(String, String)> {
    literals_after(source, "id: \"")
        .filter_map(|(id, end)| {
            let rest = &source[end..];
            let at = rest.find("summary: \"")?;
            // The summary belongs to this id only when no other id comes first.
            if rest[..at].contains("id: \"") {
                return None;
            }
            let (summary, _) = literal(rest, at + "summary: ".len())?;
            Some((id, summary))
        })
        .collect()
}

/// The non-test Rust sources below `directory`, as (path relative to it, text).
fn sources(directory: &Path) -> Vec<(String, String)> {
    let mut paths = Vec::new();
    files_with(directory, &[".rs"], &mut paths);
    paths.sort();
    paths
        .iter()
        .filter(|path| !path.to_string_lossy().ends_with("_tests.rs"))
        .map(|path| {
            let text = std::fs::read_to_string(path)
                .unwrap_or_else(|error| panic!("{} is not readable: {error}", path.display()));
            (relative(directory, path), text)
        })
        .collect()
}

/// No visible text compares rCommander with Total Commander.
#[test]
fn no_visible_text_compares_with_total_commander() {
    let root = workspace_root();
    let mut found = faults("en.json", KEYS, &catalogues::entries(&root, "en"));

    let tools = sources(&root.join("crates/rc-mcp/src/tools"));
    assert!(tools.len() > 50, "expected to read rc-mcp's tools");
    for (file, source) in &tools {
        found.extend(faults(file, TOOLS, &descriptions(source)));
        let docs = doc_lines(file, source);
        let name = file.rsplit('/').next().unwrap_or(file.as_str());
        if !listed(DOC_FILES, name) {
            found.extend(faults("doc", &[], &docs));
        }
    }

    let instructions = root.join("crates/rc-mcp/src/instructions.md");
    let text = std::fs::read_to_string(&instructions).expect("instructions.md is readable");
    found.extend(faults("instructions.md", &[], &doc_lines_of(&text)));

    let registry = sources(&root.join("crates/rc-engine/src/registry"));
    let specs: Vec<(String, String)> = registry
        .iter()
        .flat_map(|(_, source)| summaries(source))
        .collect();
    assert!(
        specs.len() > 100,
        "expected to read the registry's summaries"
    );
    found.extend(faults("summary", COMMANDS, &specs));

    assert!(
        found.is_empty(),
        "{} texts compare rCommander with Total Commander (RC-120-07); describe the feature on \
         its own, or add the name to a list in no_tc_comparison.rs with the file or format it \
         reads:\n{}",
        found.len(),
        found.join("\n")
    );
}

/// Every line of a document, as (`line <n>`, text).
fn doc_lines_of(text: &str) -> Vec<(String, String)> {
    text.lines()
        .enumerate()
        .map(|(at, line)| (format!("line {}", at + 1), line.to_owned()))
        .collect()
}

/// A new comparison is caught in each kind of text; the import's texts and words that only
/// contain the letters are not.
#[test]
fn a_new_comparison_is_caught() {
    assert!(names_tc("as in Total Commander"));
    assert!(names_tc("TC's own key"));
    assert!(names_tc("(TC)"));
    assert!(!names_tc("UTC times, TCP ports, RTC_x and tc_import"));

    let texts = [
        (
            "setting.x.help".to_owned(),
            "On: as in Total Commander.".to_owned(),
        ),
        (
            "tc_import.title".to_owned(),
            "Import from Total Commander".to_owned(),
        ),
        (
            "error.tc_ini_unreadable".to_owned(),
            "Total Commander's file".to_owned(),
        ),
    ];
    assert_eq!(
        faults("en.json", KEYS, &texts),
        ["en.json setting.x.help: On: as in Total Commander."]
    );

    let source = "#[tool(\n    description = \"Select by a Total Commander mask, \\\"*.txt\\\"\"\n)]\n\
                  pub(crate) async fn panel_select_by_mask(&self) {}\n\
                  #[tool(description = \"Import Total Commander's hotlist\")]\n\
                  pub(crate) async fn import_total_commander(&self) {}\n\
                  struct P {\n    /// Masks as Total Commander takes them.\n    a: u8,\n}\n";
    let tools = descriptions(source);
    assert_eq!(tools[0].0, "panel_select_by_mask");
    assert_eq!(faults("tool", TOOLS, &tools).len(), 1);
    assert_eq!(faults("doc", &[], &doc_lines("x.rs", source)).len(), 1);

    let registry = "CommandSpec {\n    id: \"panel.select_by_mask\",\n    class: \
                    CommandClass::Read,\n    summary: \"Select by a TC mask\",\n},\n\
                    CommandSpec {\n    id: \"file.split\",\n    class: CommandClass::Write,\n    \
                    summary: \"Split with a Total Commander .crc file\",\n},\n";
    let specs = summaries(registry);
    assert_eq!(specs.len(), 2);
    assert_eq!(
        faults("summary", COMMANDS, &specs),
        ["summary panel.select_by_mask: Select by a TC mask"]
    );
}
