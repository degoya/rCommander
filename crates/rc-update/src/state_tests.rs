use super::*;
use crate::manifest::tests::{at, manifest};

#[test]
fn a_state_round_trips_and_an_empty_or_broken_one_reads_as_fresh() {
    let mut state = UpdateState::default();
    state.floors.stable = Some(5);
    state.last_code = Some("update.fetch_failed".to_owned());
    let value = serde_json::to_value(&state).expect("value");
    assert_eq!(UpdateState::from_value(Some(value)), state);
    assert_eq!(UpdateState::from_value(None), UpdateState::default());
    assert_eq!(
        UpdateState::from_value(Some(serde_json::json!({ "floors": "nonsense" }))),
        UpdateState::default()
    );
    // A state from an older build without the newer fields still reads.
    let old = UpdateState::from_value(Some(serde_json::json!({ "floors": { "beta": 3 } })));
    assert_eq!(old.floors.beta, Some(3));
}

#[test]
fn a_failed_version_is_remembered_once_and_the_list_is_bounded() {
    let mut state = UpdateState::default();
    state.record_failure("1.2.0");
    state.record_failure("1.2.0");
    assert_eq!(state.failed, vec!["1.2.0".to_owned()]);
    assert!(state.failed_before("1.2.0"));
    for minor in 0..20 {
        state.record_failure(&format!("2.{minor}.0"));
    }
    assert_eq!(state.failed.len(), 8);
    assert!(!state.failed_before("1.2.0"));
}

/// The stored setting keeps its text: a state chrono wrote reads, and writes back the same
/// (RC-110-36).
#[test]
fn a_stored_state_keeps_its_dates() {
    let stored = serde_json::json!({
        "floors": { "stable": 1_790_000_000_u64, "beta": null },
        "last_check": "2026-09-21T14:13:20.123456700Z",
        "last_code": null,
        "offer": {
            "version": "1.8.0",
            "channel": "stable",
            "released_at": "2026-09-21T14:13:20Z",
            "notes": "",
            "artifact": null,
            "schema_change": true
        },
        "failed": [],
        "announced": null
    });
    let state = UpdateState::from_value(Some(stored.clone()));
    assert_eq!(
        state.last_check,
        Some(Timestamp::new(1_790_000_000, 123_456_700).expect("instant"))
    );
    assert_eq!(serde_json::to_value(&state).expect("value"), stored);
}

fn place(channel: Channel, source: &str) -> CheckedAt {
    CheckedAt {
        channel,
        source: source.to_owned(),
    }
}

fn kept(
    state: &UpdateState,
    running: &str,
    place: &CheckedAt,
    problem: Option<&UpdateError>,
    verified: &[UpdateManifest],
) -> bool {
    state
        .offer_kept(running, place, problem, verified)
        .is_some()
}

/// A check that reached no answer leaves the offer; one that did, a refused manifest, another
/// channel or another source does not.
#[test]
fn an_offer_outlives_only_a_check_without_an_answer() {
    let beta = place(Channel::Beta, "");
    let state = UpdateState {
        offer: Some(Offer {
            version: "1.9.0-beta.1".to_owned(),
            channel: Channel::Beta,
            released_at: at(0),
            notes: String::new(),
            artifact: None,
            schema_change: false,
        }),
        offered_at: Some(beta.clone()),
        ..UpdateState::default()
    };
    let offline = UpdateError::Fetch("no route".to_owned());
    let stable = manifest(Channel::Stable, "1.8.0", 10);
    let newer = manifest(Channel::Beta, "1.9.0-beta.2", 11);
    assert!(kept(&state, "1.8.0", &beta, Some(&offline), &[]));
    assert!(
        kept(&state, "1.8.0", &beta, Some(&offline), &[stable]),
        "only the beta part failed"
    );
    assert!(!kept(&state, "1.8.0", &beta, Some(&offline), &[newer]));
    assert!(!kept(&state, "1.8.0", &beta, None, &[]), "it went through");
    assert!(!kept(
        &state,
        "1.8.0",
        &beta,
        Some(&UpdateError::Revoked),
        &[]
    ));
    assert!(!kept(&state, "1.9.0", &beta, Some(&offline), &[]));
    for other in [
        place(Channel::Stable, ""),
        place(Channel::Beta, "https://mirror.example/"),
    ] {
        assert!(!kept(&state, "1.8.0", &other, Some(&offline), &[]));
    }
    let of_an_older_build = UpdateState {
        offered_at: None,
        ..state
    };
    assert!(!kept(
        &of_an_older_build,
        "1.8.0",
        &beta,
        Some(&offline),
        &[]
    ));
}
