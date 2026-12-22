use std::{
    collections::{BTreeSet, HashMap, HashSet},
    io,
};

use super::{Old, in_use, met};

/// The indices of the old entries `names` (a name ending in `/` is a folder) the new entry
/// `name` meets, the update adding `new` and dropping `remove` already.
fn meets(names: &[&str], name: &str, new: &[&str], remove: &[u64]) -> Vec<u64> {
    let olds: Vec<Old> = (0_u64..)
        .zip(names)
        .map(|(index, name)| Old {
            index,
            name: name.trim_end_matches('/').to_owned(),
            dir: name.ends_with('/'),
            size: 1,
            modified: None,
        })
        .collect();
    let mut by_name: HashMap<String, Vec<&Old>> = HashMap::new();
    for old in &olds {
        by_name
            .entry(old.name.to_lowercase())
            .or_default()
            .push(old);
    }
    let new: HashSet<String> = new.iter().map(|&name| name.to_owned()).collect();
    let remove: BTreeSet<u64> = remove.iter().copied().collect();
    met(name, &by_name, &new, &remove)
        .into_iter()
        .map(|old| old.index)
        .collect()
}

/// RC-120-87: the exact name and its duplicates, never its other spellings.
#[test]
fn a_new_entry_meets_the_entries_of_exactly_its_name() {
    let names = ["Makefile", "makefile", "Makefile"];
    assert_eq!(meets(&names, "Makefile", &["Makefile"], &[]), [0, 2]);
    assert_eq!(meets(&names, "makefile", &["makefile"], &[]), [1]);
}

#[test]
fn only_without_the_exact_name_does_case_not_count() {
    assert_eq!(meets(&["Readme.md"], "README.MD", &["README.MD"], &[]), [0]);
    assert!(meets(&["Readme.md"], "other", &["other"], &[]).is_empty());
}

/// Two new files that differ only in case: the old entry belongs to the one of its name, and one
/// replaced already is not asked about again.
#[test]
fn an_old_entry_is_met_by_one_new_one() {
    let new = ["Makefile", "makefile"];
    assert_eq!(meets(&["Makefile"], "Makefile", &new, &[]), [0]);
    assert!(meets(&["Makefile"], "makefile", &new, &[]).is_empty());
    assert_eq!(meets(&["MAKEFILE"], "Makefile", &new, &[]), [0]);
    assert!(meets(&["MAKEFILE"], "makefile", &new, &[0]).is_empty());
}

#[test]
fn a_folder_of_the_exact_name_goes_before_a_file_in_another_case() {
    assert_eq!(meets(&["Build", "build/"], "build", &["build"], &[]), [1]);
    assert_eq!(meets(&["Build"], "build", &["build"], &[]), [0]);
}

/// Access denied is "open elsewhere" on Windows only (RC-110-26): on Linux it is a folder that
/// may not be written to, reported as such at once instead of after five tries.
#[test]
fn access_denied_means_in_use_on_windows_only() {
    let denied = io::Error::from(io::ErrorKind::PermissionDenied);
    assert_eq!(in_use(&denied), cfg!(windows));
    // `ERROR_SHARING_VIOLATION` is Windows' number; elsewhere 32 is a broken pipe.
    assert_eq!(in_use(&io::Error::from_raw_os_error(32)), cfg!(windows));
    assert!(!in_use(&io::Error::from(io::ErrorKind::NotFound)));
}
