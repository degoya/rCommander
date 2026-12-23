//! What the Plugins page and the preview of a package say of a plugin that shows files of its own
//! (RC-120-41, RC-130-09): the address its tree has in the path bar, what the plugin may do there,
//! from its manifest's `[filesystem]`, and what it reaches in the network, in plain words. rCommander offers nothing the manifest does not name, so what is missing here
//! the plugin is never asked for.

use rc_engine::FilesystemInfo;

use crate::i18n::t;

/// The lines for `tree` of a plugin of the kind `kind` (`filesystem` or `connection`).
pub fn lines(tree: &FilesystemInfo, kind: &str) -> Vec<String> {
    // A connection's tree carries the connection's name.
    let place = if kind == "connection" {
        "\u{2026}/"
    } else {
        "/"
    };
    let location = format!("{}://{place}", tree.scheme);
    let mut lines = vec![
        t!("settings.plugins.scheme", location = location),
        t!("settings.plugins.tree_reads").to_owned(),
    ];
    let has = |names: &[&str]| {
        tree.features
            .iter()
            .any(|one| names.contains(&one.as_str()))
    };
    let rights = [
        (
            has(&["write", "append"]),
            t!("settings.plugins.tree_writes"),
        ),
        (has(&["mkdir"]), t!("settings.plugins.tree_makes_folders")),
        (
            has(&["rename", "rename_folders"]),
            t!("settings.plugins.tree_renames"),
        ),
        (has(&["delete"]), t!("settings.plugins.tree_deletes")),
        (
            has(&["set_mtime", "set_attributes"]),
            t!("settings.plugins.tree_sets_times"),
        ),
    ];
    let before = lines.len();
    lines.extend(
        rights
            .into_iter()
            .filter(|(may, _)| *may)
            .map(|(_, text)| text.to_owned()),
    );
    if lines.len() == before {
        lines.push(t!("settings.plugins.tree_reads_only").to_owned());
    }
    // A connection's manifest can name no other target, a file system's none at all.
    lines.push(
        if kind == "connection" {
            t!("settings.plugins.reaches_entered")
        } else {
            t!("settings.plugins.reaches_nothing")
        }
        .to_owned(),
    );
    lines
}

#[cfg(test)]
#[path = "plugins_tree_tests.rs"]
mod tests;
