//! Guards the accent as text (RC-130-45): a text or a sign in the accent takes
//! `tokens.accent_text`, which reads at 4.5:1 on the look's backgrounds; `tokens.accent` is the
//! colour as chosen, for a fill, a bar, a border or a selection. [`FILLS`] counts those uses per
//! file of `src/app`, so a new one is either text - and takes `accent_text` - or a row here.

use crate::{files_with, relative, scan::code_only, workspace_root};

/// The files of `crates/rcommander/src/app` that draw with the accent as chosen, and how often.
const FILLS: &[(&str, usize)] = &[
    // The bar of the change shown, the frame of the edited line.
    ("compare/diff_view.rs", 2),
    // The spinner beside a running test.
    ("connections/view.rs", 1),
    // The spinner while a key is entered on a server.
    ("connections/view/key_setup.rs", 1),
    // The line where a dragged entry would go.
    ("connections/view/tree.rs", 1),
    // The current drive's border.
    ("drive_bar/view.rs", 1),
    // A running job's stripe.
    ("queue_window/view.rs", 1),
    // The border around a setting that was looked for.
    ("settings/find.rs", 1),
    // The bar where a dragged tab would go.
    ("tabs/view.rs", 1),
    // A folder's share, as a bar.
    ("tools/disk_usage_view.rs", 1),
    // The selected text's background.
    ("viewer/draw.rs", 1),
    ("viewer/markdown_view.rs", 1),
    // The accent a viewer plugin is told.
    ("viewer/plugin.rs", 1),
];

/// How often `source` draws with `tokens.accent` - not `tokens.accent_text` - comments and texts
/// aside.
fn uses(source: &str) -> usize {
    code_only(source)
        .split("tokens.accent")
        .skip(1)
        .filter(|rest| !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
        .count()
}

#[test]
fn the_accent_as_chosen_is_never_text() {
    let app = workspace_root().join("crates/rcommander/src/app");
    let mut sources = Vec::new();
    files_with(&app, &[".rs"], &mut sources);
    assert!(!sources.is_empty(), "expected to scan src/app");
    let mut found: Vec<(String, usize)> = sources
        .iter()
        .map(|path| (relative(&app, path), path))
        .filter(|(name, _)| !name.ends_with("tests.rs"))
        .map(|(name, path)| {
            (
                name,
                uses(&std::fs::read_to_string(path).expect("a source")),
            )
        })
        .filter(|(_, count)| *count > 0)
        .collect();
    found.sort();
    let mut fills: Vec<(String, usize)> = FILLS
        .iter()
        .map(|(name, count)| ((*name).to_owned(), *count))
        .collect();
    fills.sort();
    assert_eq!(
        found, fills,
        "text and signs take tokens.accent_text; a new fill, bar or border in tokens.accent is \
         counted in FILLS (left: the sources, right: FILLS)"
    );
}

#[test]
fn the_accent_as_text_and_comments_do_not_count() {
    let source = "// tokens.accent\n\
                  let a = text(b).color(tokens.accent_text);\n\
                  let c = \"tokens.accent\";\n\
                  let d = (e, tokens.accent);\n\
                  let f = Color { a: 0.3, ..tokens.accent };\n";
    assert_eq!(uses(source), 2);
}
