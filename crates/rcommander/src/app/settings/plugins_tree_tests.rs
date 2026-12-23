//! The words the Plugins page has for a tree's address and rights.

use rc_engine::FilesystemInfo;

use super::lines;
use crate::i18n::t;

fn tree(features: &[&str]) -> FilesystemInfo {
    FilesystemInfo {
        scheme: "demo".to_owned(),
        features: features.iter().map(|one| (*one).to_owned()).collect(),
    }
}

#[test]
fn a_tree_without_features_is_read_only() {
    let expected = [
        "Address: demo:///",
        t!("settings.plugins.tree_reads"),
        t!("settings.plugins.tree_reads_only"),
        t!("settings.plugins.reaches_nothing"),
    ];
    assert_eq!(lines(&tree(&[]), "filesystem"), expected);
    // What changes nothing is no right to name.
    let shown = lines(&tree(&["free_space", "whole_writes"]), "filesystem");
    assert_eq!(shown, expected);
}

#[test]
fn every_right_is_named_once() {
    let all = [
        "write",
        "append",
        "rename",
        "rename_folders",
        "mkdir",
        "delete",
        "set_mtime",
        "set_attributes",
    ];
    assert_eq!(
        lines(&tree(&all), "connection"),
        [
            "Address: demo://\u{2026}/",
            t!("settings.plugins.tree_reads"),
            t!("settings.plugins.tree_writes"),
            t!("settings.plugins.tree_makes_folders"),
            t!("settings.plugins.tree_renames"),
            t!("settings.plugins.tree_deletes"),
            t!("settings.plugins.tree_sets_times"),
            t!("settings.plugins.reaches_entered"),
        ]
    );
    let deletes = lines(&tree(&["delete"]), "filesystem");
    assert!(deletes.contains(&t!("settings.plugins.tree_deletes").to_owned()));
    assert!(!deletes.contains(&t!("settings.plugins.tree_reads_only").to_owned()));
}
