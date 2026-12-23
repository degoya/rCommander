//! The order in which a file's packer is decided, without a plugin: the person's word, then the
//! manifests, and the built-in formats' extensions given to nobody.

use std::collections::BTreeMap;

use rc_plugin_host::MatchSection;

use super::chosen;
use crate::settings::parse_associations;

const CPIO: &str = "019d0000-0000-7000-8000-0000000000c1";
const ISO: &str = "019d0000-0000-7000-8000-0000000000c2";
const VIEWER: &str = "019d0000-0000-7000-8000-0000000000a1";

fn matching(extensions: &[&str], max_size: Option<u64>) -> MatchSection {
    MatchSection {
        extensions: extensions.iter().map(|&ext| ext.to_owned()).collect(),
        max_size,
        ..MatchSection::default()
    }
}

/// The id of the packer that opens `name` of `size` bytes with `plugins.associations` as `text`:
/// of one for `.cpio`, and one for `.iso` and `.cpio` up to 100 bytes.
fn opener(text: &str, name: &str, size: u64) -> Option<&'static str> {
    let packers = [
        (CPIO, matching(&["cpio"], None)),
        (ISO, matching(&["iso", "cpio"], Some(100))),
    ];
    let associations: BTreeMap<String, String> = parse_associations(text)
        .expect("a stored value")
        .into_iter()
        .collect();
    let claims = packers.iter().map(|(id, matching)| (*id, matching));
    chosen(claims, &associations, name, &[], size).map(|at| [CPIO, ISO][at])
}

#[test]
fn without_a_word_the_manifests_decide() {
    assert_eq!(opener("", "a.cpio", 1), Some(CPIO));
    assert_eq!(opener("", "a.ISO", 1), Some(ISO));
    assert_eq!(opener("", "a.iso", 101), None);
    assert_eq!(opener("", "a.dat", 1), None);
    assert_eq!(opener("", "cpio", 1), None);
}

#[test]
fn an_extension_is_given_to_a_packer() {
    let given = format!("cpio={ISO} dat={CPIO}");
    assert_eq!(opener(&given, "a.CPIO", 1), Some(ISO));
    // Its `max_size` holds; the next one's claim counts then.
    assert_eq!(opener(&given, "a.cpio", 101), Some(CPIO));
    // An extension no manifest claims.
    assert_eq!(opener(&given, "a.dat", 1), Some(CPIO));
}

#[test]
fn an_extension_is_taken_from_every_packer() {
    assert_eq!(opener("cpio=no-packer", "a.cpio", 1), None);
    assert_eq!(opener("cpio=no-packer", "a.iso", 1), Some(ISO));
}

/// The values stored before RC-130-06 name viewers; a packer goes on as it did.
#[test]
fn an_id_that_is_no_packers_changes_nothing() {
    assert_eq!(opener(&format!("cpio={VIEWER}"), "a.cpio", 1), Some(CPIO));
    assert_eq!(opener(&format!("dat={VIEWER}"), "a.dat", 1), None);
}

#[test]
fn a_built_in_formats_extension_is_given_to_nobody() {
    for name in ["a.zip", "a.7z", "a.tar", "a.tar.gz", "a.rar"] {
        let extension = name.rsplit('.').next().unwrap_or_default();
        let given = format!("{extension}={CPIO}");
        assert_eq!(opener(&given, name, 1), None, "{name}");
    }
}
