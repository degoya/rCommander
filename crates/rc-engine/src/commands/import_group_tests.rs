//! The groups every connection import shares: folders matched ignoring ASCII case, in the
//! file's order, each under the import's own root folder. The hold under MCP is tested through
//! each import (`ssh_import_tests.rs`, `rdm_import_tests.rs`, `tc_import_tests.rs`).

use rc_db::connections::{ImportCandidate, ImportTarget};

use super::{Group, add_to_group, group_target};
use crate::ConnectionDraft;

fn candidate(key: &str) -> ImportCandidate {
    ImportCandidate {
        key: key.to_owned(),
        selected: true,
        draft: ConnectionDraft::new(key, "example.org"),
    }
}

fn folders(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn entries_of_one_folder_share_a_group_in_file_order() {
    let mut groups: Vec<Group> = Vec::new();
    add_to_group(&mut groups, &folders(&["Work", "Web"]), 0, candidate("a"));
    add_to_group(&mut groups, &folders(&[]), 1, candidate("b"));
    add_to_group(&mut groups, &folders(&["work", "WEB"]), 2, candidate("c"));
    add_to_group(&mut groups, &folders(&["Work"]), 3, candidate("d"));
    let shape: Vec<(Vec<String>, Vec<usize>)> = groups
        .iter()
        .map(|group| (group.folders.clone(), group.members.clone()))
        .collect();
    assert_eq!(
        shape,
        [
            (folders(&["Work", "Web"]), vec![0, 2]),
            (folders(&[]), vec![1]),
            (folders(&["Work"]), vec![3]),
        ]
    );
    let keys: Vec<&str> = groups[0]
        .candidates
        .iter()
        .map(|candidate| candidate.key.as_str())
        .collect();
    assert_eq!(keys, ["a", "c"]);
}

#[test]
fn a_group_goes_below_the_import_s_root_folder() {
    assert_eq!(
        group_target("Imported", &folders(&["Work", "Web"])),
        ImportTarget::RootPath(folders(&["Imported", "Work", "Web"]))
    );
    assert_eq!(
        group_target("Imported", &[]),
        ImportTarget::RootPath(folders(&["Imported"]))
    );
}
