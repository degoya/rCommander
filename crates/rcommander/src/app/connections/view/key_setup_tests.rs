//! What the question and the result of the key sign-in say (RC-130-82).

use rc_engine::ConnectionId;

use super::*;

fn plan(user: &str, host: &str) -> KeySetupPlan {
    KeySetupPlan {
        question: 1,
        connection_id: ConnectionId(1),
        name: "web".into(),
        user: user.into(),
        host: host.into(),
        port: 2222,
        hops: Vec::new(),
        line: "ssh-ed25519 AAAAC3 rCommander 2026-12-25".into(),
        new_key: true,
        step: KeySetupStep::Append,
    }
}

#[test]
fn the_address_names_user_host_and_port() {
    assert_eq!(address(&plan("ops", "web.lan")), "ops@web.lan:2222");
    assert_eq!(address(&plan("", "web.lan")), "web.lan:2222");
    assert_eq!(address(&plan("ops", "fe80::1")), "ops@[fe80::1]:2222");
}

/// Every place and every trouble has a reason that names the path, and no two troubles share one.
#[test]
fn every_stop_has_its_own_reason() {
    let troubles = [
        KeyTrouble::Link,
        KeyTrouble::WrongKind,
        KeyTrouble::OtherOwner,
        KeyTrouble::OpenToOthers,
        KeyTrouble::Unknown,
        KeyTrouble::TooLarge,
    ];
    for place in [KeyPlace::Home, KeyPlace::Folder, KeyPlace::File] {
        let mut said: Vec<String> = troubles
            .iter()
            .map(|&trouble| reason(KeyStop { place, trouble }))
            .collect();
        assert!(said.iter().all(|text| text.contains(place.path())));
        said.sort();
        said.dedup();
        assert_eq!(said.len(), troubles.len());
    }
}

/// A sign-in that works proves the line: no doubt is told beside it. Otherwise it is told.
#[test]
fn a_doubt_about_the_line_is_told_unless_the_sign_in_works() {
    assert_eq!(line_state(KeyLineState::Unknown, true), None);
    assert!(line_state(KeyLineState::Added, true).is_some());
    let unknown = line_state(KeyLineState::Unknown, false);
    assert!(unknown.is_some());
    assert_ne!(unknown, line_state(KeyLineState::Refused, false));
}
