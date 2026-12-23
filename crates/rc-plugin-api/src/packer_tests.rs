//! The packer records as the manifest and the host's answers spell them.

use super::{ATTRIBUTE_MASK, ArchiveEntry, Entry, EntryKind, PackerFeature};

#[test]
fn a_feature_is_spelled_as_the_manifest_names_it() {
    for feature in [
        PackerFeature::Pack,
        PackerFeature::Modify,
        PackerFeature::Delete,
        PackerFeature::Encrypt,
        PackerFeature::Level,
    ] {
        let spelled = serde_json::to_string(&feature).expect("a feature serialises");
        assert_eq!(spelled, format!("\"{}\"", feature.as_str()));
    }
}

#[test]
fn the_attribute_mask_keeps_the_four_bits_of_the_contract() {
    assert_eq!(ATTRIBUTE_MASK, 0x27);
}

#[test]
fn an_archive_entry_round_trips() {
    let entry = ArchiveEntry {
        folder: "docs/old".to_owned(),
        entry: Entry {
            name: "a.txt".to_owned(),
            kind: EntryKind::File,
            size: Some(3),
            modified: Some("2025-11-19T10:00:00+00:00".to_owned()),
            attributes: 0x1,
        },
        packed: None,
        encrypted: false,
    };
    let text = serde_json::to_string(&entry).expect("an entry serialises");
    assert!(text.contains("\"kind\":\"file\""), "{text}");
    let back: ArchiveEntry = serde_json::from_str(&text).expect("an entry parses");
    assert_eq!(back, entry);
}
