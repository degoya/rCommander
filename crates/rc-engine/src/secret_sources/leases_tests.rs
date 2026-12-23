//! The lease book (RC-100-38, RC-130-11): a lease stands for its connection, kind, source and entry
//! until shortly before its end; it goes back with the last login that uses it, and one that is
//! lent to a login given up meanwhile at once.

use rc_plugin_api::secrets::LeaseTarget;
use rc_plugin_host::Lease;
use rc_vault::{ExposeSecret as _, SecretString};

use super::{Claimant, EXPIRY_MARGIN_SECS, Found, Leases, Lending, Returned};
use crate::{ConnectionId, SecretKind, SecretRef, SecretSourceRef};

const NOW: u64 = 1_800_000_000;

fn reference(connection: i64, kind: SecretKind, entry: &str) -> SecretSourceRef {
    SecretSourceRef {
        connection_id: ConnectionId(connection),
        kind,
        source: "plugin:019d0000-0000-7000-8000-0000000000b1".to_owned(),
        entry_id: entry.to_owned(),
        entry_label: "web (root)".to_owned(),
    }
}

fn password(entry: &str) -> SecretSourceRef {
    reference(1, SecretKind::Password, entry)
}

fn target(host: &str) -> LeaseTarget {
    LeaseTarget {
        host: host.to_owned(),
        address: None,
        port: 22,
        user: Some("root".to_owned()),
    }
}

/// A lease of a source that was not told its target.
fn lending(id: &str, expires: Option<u64>) -> Lending {
    Lending {
        lease: Lease {
            id: id.to_owned(),
            value: SecretString::from(format!("value of {id}")),
            user: Some("lent-account".to_owned()),
            expires,
        },
        name: "Vault".to_owned(),
        target: None,
        lender: None,
    }
}

/// `lending` held for `reference` by a login that goes on.
fn held(book: &Leases, reference: &SecretSourceRef, lending: Lending) -> Claimant {
    let login = book.begin(false);
    assert!(book.hold(reference, lending, login).is_none());
    login
}

fn value(found: Found) -> Option<String> {
    match found {
        Found::Value(lent, by) => {
            assert_eq!(lent.user.as_deref(), Some("lent-account"));
            assert_eq!((by.source.as_str(), by.user), ("Vault", lent.user));
            Some(lent.value.expose_secret().to_owned())
        }
        Found::Stale(_) | Found::Nothing => None,
    }
}

fn ids(leases: Vec<Returned>) -> Vec<String> {
    let mut ids: Vec<_> = leases.into_iter().map(|lease| lease.lease_id).collect();
    ids.sort();
    ids
}

#[test]
fn a_lease_stands_until_shortly_before_its_end() {
    let book = Leases::default();
    let first = held(&book, &password("7c17"), lending("l-1", Some(NOW + 600)));
    let find = |now, login| book.find(&password("7c17"), &target("db01"), now, login);
    assert_eq!(value(find(NOW, first)).as_deref(), Some("value of l-1"));

    // Within the margin of its end no other login takes it; the first one keeps it until its end.
    let late = NOW + 600 - EXPIRY_MARGIN_SECS;
    let second = book.begin(false);
    assert!(matches!(find(late, second), Found::Nothing));
    assert_eq!(book.held_by(ConnectionId(1)), 1);
    assert!(matches!(find(late, first), Found::Stale(_)));
    assert_eq!(book.held_by(ConnectionId(1)), 0);
}

#[test]
fn a_lease_serves_only_its_own_entry_kind_and_connection() {
    let book = Leases::default();
    held(&book, &password("7c17"), lending("l-1", None));
    let other = book.begin(false);
    for elsewhere in [
        reference(2, SecretKind::Password, "7c17"),
        reference(1, SecretKind::Key, "7c17"),
        // The mapping moved to another entry.
        password("9a01"),
    ] {
        let found = book.find(&elsewhere, &target("db01"), NOW, other);
        assert!(matches!(found, Found::Nothing), "{elsewhere:?}");
    }
}

/// A lease lent for a server serves that one alone (RC-130-11): another host, port or user of the
/// connection asks anew. Its address may change with the name's: it was only told.
#[test]
fn a_lease_lent_for_a_server_serves_no_other() {
    let other_host = target("db02");
    let mut other_port = target("db01");
    other_port.port = 2222;
    let mut other_user = target("db01");
    other_user.user = None;
    let mut moved = target("db01");
    moved.address = Some("203.0.113.7".to_owned());
    for (asked, serves) in [
        (&other_host, false),
        (&other_port, false),
        (&other_user, false),
        (&moved, true),
    ] {
        let book = Leases::default();
        let mut lent = lending("l-1", None);
        lent.target = Some(target("db01"));
        held(&book, &password("7c17"), lent);
        let found = book.find(&password("7c17"), asked, NOW, book.begin(false));
        assert_eq!(value(found).is_some(), serves, "{asked:?}");
    }
}

/// Nobody gives back what another still uses.
#[test]
fn a_lease_goes_back_with_its_last_user() {
    let book = Leases::default();
    let first = held(&book, &password("a"), lending("l-1", None));
    let second = book.begin(false);
    assert!(value(book.find(&password("a"), &target("db01"), NOW, second)).is_some());
    assert!(book.end(first).is_empty());
    assert!(book.end(first).is_empty(), "again does nothing");
    assert_eq!(ids(book.end(second)), ["l-1"]);
}

/// A test takes no lease of a session and gives none to one.
#[test]
fn a_test_shares_no_lease() {
    let book = Leases::default();
    let session = held(&book, &password("a"), lending("l-1", None));
    let test = book.begin(true);
    let find = |login| book.find(&password("a"), &target("db01"), NOW, login);
    assert!(matches!(find(test), Found::Nothing));
    assert!(
        book.hold(&password("a"), lending("l-2", None), test)
            .is_none()
    );
    assert_eq!(value(find(test)).as_deref(), Some("value of l-2"));
    assert_eq!(ids(book.end(session)), ["l-1"]);
    assert!(matches!(find(book.begin(false)), Found::Nothing));
    assert_eq!(ids(book.end(test)), ["l-2"]);
}

/// What is lent after its login was given up, or as rCommander ends, is nobody's: back at once.
#[test]
fn a_lease_without_a_login_is_not_held() {
    let book = Leases::default();
    let [given_up, late] = [book.begin(false), book.begin(false)];
    book.end(given_up);
    let homeless = book.hold(&password("a"), lending("l-1", None), given_up);
    assert_eq!(homeless.expect("not held").lease_id, "l-1");
    assert!(book.take_all().is_empty());
    let homeless = book.hold(&password("a"), lending("l-2", None), late);
    assert_eq!(homeless.expect("not held").lease_id, "l-2");
    assert_eq!(book.held_by(ConnectionId(1)), 0);
}

/// A running session's own lease, whatever the connection names now, while it stands.
#[test]
fn a_session_reads_its_own_lease() {
    let book = Leases::default();
    let session = held(&book, &password("a"), lending("l-1", Some(NOW + 600)));
    let secret = SecretRef {
        connection: ConnectionId(1),
        kind: SecretKind::Password,
    };
    let own = |now, login| book.own(secret, now, login).is_some();
    assert!(own(NOW, session));
    assert!(!own(NOW + 600, session));
    assert!(!own(NOW, book.begin(false)));
    assert_eq!(ids(book.leave(secret, session)), ["l-1"]);
}

#[test]
fn leases_are_taken_out_per_source() {
    let book = Leases::default();
    let mut other = reference(2, SecretKind::Password, "b");
    other.source = "plugin:019d0000-0000-7000-8000-0000000000b2".to_owned();
    held(&book, &password("a"), lending("l-1", None));
    held(&book, &other, lending("l-2", None));
    assert_eq!(ids(book.take_from(&password("a").source)), ["l-1"]);
    assert_eq!(book.held_by(ConnectionId(1)), 0);
    assert_eq!(book.held_by(ConnectionId(2)), 1);
    assert_eq!(ids(book.take_all()), ["l-2"]);
}

#[test]
fn a_reason_is_kept_per_connection() {
    let book = Leases::default();
    book.set_reason(ConnectionId(1), Some("ticket 4711".to_owned()));
    assert_eq!(book.reason(ConnectionId(1)).as_deref(), Some("ticket 4711"));
    assert_eq!(book.reason(ConnectionId(2)), None);
    book.set_reason(ConnectionId(1), None);
    assert_eq!(book.reason(ConnectionId(1)), None);
}
