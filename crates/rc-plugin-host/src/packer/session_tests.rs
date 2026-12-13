//! Which failure stands for an entry of one `extract`.

use rc_plugin_types::{Failure, FailureKind};

use super::merge;
use crate::{bindings::rcommander::plugin::types, failure::codes};

fn reported(code: &str) -> types::Failure {
    types::Failure {
        kind: types::FailureKind::BadData,
        code: Some(code.to_owned()),
        params: Vec::new(),
    }
}

fn host(code: &str) -> Failure {
    Failure::coded(FailureKind::BadData, code)
}

const WANTED: [(u64, u64); 3] = [(1, 10), (4, 20), (9, 30)];

#[test]
fn the_plugins_reason_stands_for_an_entry_it_never_finished() {
    let failed = merge(
        vec![(4, host(codes::PLUGIN_ENTRY_UNFINISHED))],
        vec![(4, reported("cpio.checksum"))],
        &WANTED,
    );
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].0, 4);
    assert_eq!(failed[0].1.code(), Some("cpio.checksum"));
}

#[test]
fn the_hosts_finding_stands_against_the_plugins_word() {
    let failed = merge(
        vec![(1, host(codes::PLUGIN_ENTRY_LENGTH))],
        vec![(1, reported("cpio.fine"))],
        &WANTED,
    );
    assert_eq!(failed[0].1.code(), Some(codes::PLUGIN_ENTRY_LENGTH));
}

#[test]
fn an_entry_in_place_the_plugin_calls_failed_is_failed() {
    let failed = merge(Vec::new(), vec![(9, reported("cpio.checksum"))], &WANTED);
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].0, 9);
}

#[test]
fn an_index_the_call_never_wanted_is_ignored() {
    let failed = merge(Vec::new(), vec![(7, reported("cpio.checksum"))], &WANTED);
    assert!(failed.is_empty());
}

#[test]
fn a_plugin_cannot_claim_one_of_the_hosts_codes() {
    let failed = merge(Vec::new(), vec![(1, reported("plugin_crashed"))], &WANTED);
    assert_eq!(failed[0].1.code(), None);
}
