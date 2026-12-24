//! The preview: what a package is and where its key stands, before anything is installed.

use super::*;
use crate::{
    installed::InstalledKeys,
    parse_package_digest,
    test_fixtures::{
        PLUGIN_ID, filesystem_manifest, packer_manifest_text, secrets_manifest,
        secrets_manifest_text, tampered,
    },
    test_support::{signing_key, viewer_package},
};

const KEY_ID: &str = "example-release-v1";

fn package(signed: bool) -> Vec<u8> {
    viewer_package(PLUGIN_ID, "1.2.0", KEY_ID, &signing_key(7), signed)
}

#[test]
fn an_unknown_key_asks_by_its_fingerprint_and_a_trusted_one_does_not() {
    let preview = preview_package(&package(true), &PluginVerifier::new(false)).expect("preview");
    assert_eq!(preview.key, KeyStatus::Untrusted);
    assert_eq!(
        preview.fingerprint.as_deref(),
        Some(key_fingerprint(&signing_key(7).verifying_key()).as_str())
    );
    assert_eq!(
        (preview.name.as_str(), preview.version.as_str()),
        ("CSV table", "1.2.0")
    );
    assert_eq!(preview.permissions.extensions, ["csv", "tsv"]);
    assert_eq!(preview.permissions.outputs, ["text"]);
    assert!(preview.permissions.capabilities.is_empty());
    assert!(preview.installable(false));

    let verifier = PluginVerifier::new(false);
    verifier
        .trust_key(KEY_ID.to_owned(), signing_key(7).verifying_key())
        .expect("trust");
    assert_eq!(
        preview_package(&package(true), &verifier)
            .expect("preview")
            .key,
        KeyStatus::Trusted
    );
    let other = PluginVerifier::new(false);
    other
        .trust_key(KEY_ID.to_owned(), signing_key(8).verifying_key())
        .expect("trust");
    let mismatch = preview_package(&package(true), &other).expect("preview");
    assert_eq!(mismatch.key, KeyStatus::Mismatch);
    assert!(!mismatch.installable(true));
}

#[test]
fn a_revoked_key_and_a_withdrawn_digest_are_shown_and_not_installable() {
    let verifier = PluginVerifier::new(false);
    let fingerprint = key_fingerprint(&signing_key(7).verifying_key());
    verifier
        .revoked_keys()
        .insert(&fingerprint)
        .expect("revoke");
    let preview = preview_package(&package(true), &verifier).expect("preview");
    assert_eq!(preview.key, KeyStatus::Revoked);
    assert!(!preview.installable(false));

    let verifier = PluginVerifier::new(false);
    let digest = parse_package_digest(&preview.package_digest).expect("digest");
    verifier.revoked_digests().insert(digest).expect("withdraw");
    let preview = preview_package(&package(true), &verifier).expect("preview");
    assert!(preview.withdrawn && !preview.installable(false));
}

#[test]
fn unsigned_is_marked_and_a_broken_signature_is_no_package() {
    let unsigned = preview_package(&package(false), &PluginVerifier::new(false)).expect("preview");
    assert_eq!(unsigned.key, KeyStatus::Unsigned);
    assert_eq!(unsigned.fingerprint, None);
    assert!(!unsigned.installable(false) && unsigned.installable(true));

    let changed = tampered(&package(true), "component.wasm", |bytes| bytes.push(0));
    assert!(preview_package(&changed, &PluginVerifier::new(false)).is_err());
}

/// What `new` adds to `old`.
fn added(old: &PluginManifest, new: &PluginManifest) -> Vec<String> {
    Permissions::of(old).added_by(&Permissions::of(new))
}

/// RC-130-16: a newly claimed extension, name or leading-byte pattern hands the plugin files it did
/// not see before; an output does not.
#[test]
fn a_new_claim_is_named_and_an_output_is_no_right() {
    let claims = |extensions: &str, names: &str, magic: &str, output: &str| {
        let mut manifest = secrets_manifest(None);
        let list = |text: &str| text.split_whitespace().map(str::to_owned).collect();
        manifest.matching.extensions = list(extensions);
        manifest.matching.names = list(names);
        manifest.matching.magic = vec![crate::MagicManifest {
            offset: 4,
            hex: magic.to_owned(),
        }];
        let mut permissions = Permissions::of(&manifest);
        permissions.outputs = vec![output.to_owned()];
        permissions
    };
    let old = claims("csv", "", "AB01", "text");
    let new = claims("csv tsv", "Dockerfile tree_delete", "ab02", "markdown");
    assert_eq!(
        old.added_by(&new),
        [
            "file .tsv",
            "file Dockerfile",
            "file tree_delete",
            "magic 4 ab02"
        ]
    );
    // The same claims, the bytes written otherwise, with another output.
    assert!(
        old.added_by(&claims("csv", "", "ab01", "markdown"))
            .is_empty()
    );
}

/// RC-130-16: a tree's features count by what the preview says of them; those that change nothing
/// more do not.
#[test]
fn a_tree_that_may_do_more_adds_a_right_and_the_same_tree_none() {
    let writes = filesystem_manifest(r#""write""#);
    let deletes = filesystem_manifest(r#""write", "delete""#);
    assert_eq!(added(&writes, &deletes), ["tree_delete"]);
    assert!(added(&deletes, &deletes).is_empty());
    assert!(added(&deletes, &writes).is_empty(), "a right given up");
    let same = filesystem_manifest(r#""write", "append", "free_space""#);
    assert!(added(&writes, &same).is_empty());
    let all = filesystem_manifest(r#""write", "mkdir", "rename", "delete", "set_mtime""#);
    assert_eq!(
        added(&filesystem_manifest(""), &all),
        [
            "tree_write",
            "tree_mkdir",
            "tree_rename",
            "tree_delete",
            "tree_times"
        ]
    );
}

/// RC-130-16: the same for a packer's features and a source that lends its secrets.
#[test]
fn a_packer_that_writes_and_a_source_that_lends_add_rights() {
    let packer = |features: &str| {
        parse_manifest(packer_manifest_text(features, "").as_bytes()).expect("a manifest")
    };
    let packs = packer(r#""pack""#);
    assert_eq!(added(&packer(""), &packs), ["pack_create"]);
    assert_eq!(
        added(&packs, &packer(r#""pack", "modify", "delete", "level""#)),
        ["pack_modify", "pack_delete"]
    );
    let lends = secrets_manifest_text(None, "[secrets]\ncheckout = true\n");
    let lends = parse_manifest(lends.as_bytes()).expect("a manifest");
    assert_eq!(
        added(&secrets_manifest(None), &lends),
        ["lends_secrets", "told_server"]
    );
}

/// RC-130-16: a secret slot more is new, one less or another order is not.
#[test]
fn only_a_further_secret_slot_is_new() {
    let slots = |line: &str| Permissions {
        capabilities: vec![line.to_owned()],
        ..Permissions::default()
    };
    let two = slots("secrets a, b");
    assert_eq!(
        slots("secrets a").added_by(&two),
        ["secrets a, b"],
        "named with the slots it asks for"
    );
    assert!(two.added_by(&slots("secrets b")).is_empty());
    assert!(two.added_by(&slots("secrets b, a")).is_empty());
    assert_eq!(two.added_by(&slots("secrets c")), ["secrets c"]);
    assert_eq!(Permissions::default().added_by(&two), ["secrets a, b"]);
}

/// RC-130-30: a slot kept for the host's signature that the plugin fills in itself from now on is
/// named; one it gives up, and one signed as before, is not.
#[test]
fn a_slot_no_longer_kept_for_the_signature_is_named() {
    let lines = |lines: &[&str]| Permissions {
        capabilities: lines.iter().map(|line| (*line).to_owned()).collect(),
        ..Permissions::default()
    };
    let signs = lines(&["secrets a, b", "sign aws-sigv4 s3: a, b"]);
    assert_eq!(signs.added_by(&lines(&["secrets a, b"])), ["sends a, b"]);
    assert_eq!(signs.added_by(&lines(&["secrets b"])), ["sends b"]);
    let less = lines(&["secrets a, b", "sign aws-sigv4 s3: a"]);
    assert_eq!(
        signs.added_by(&less),
        ["sign aws-sigv4 s3: a", "sends b"],
        "the grant is another one as well"
    );
    assert!(signs.added_by(&signs).is_empty());
    assert!(signs.added_by(&lines(&[])).is_empty());
    assert!(
        lines(&["secrets a, b"])
            .added_by(&lines(&["secrets a, b"]))
            .is_empty()
    );
}

/// A secret source's loopback port is part of what the person confirms, so an update that moves
/// it asks again (RC-100-33).
#[test]
fn the_granted_port_is_shown_and_a_moved_one_is_new() {
    let granted = Permissions::of(&crate::test_fixtures::secrets_manifest(Some(8087)));
    assert_eq!(granted.capabilities, ["net_http localhost:8087"]);
    let moved = Permissions::of(&crate::test_fixtures::secrets_manifest(Some(8088)));
    assert_eq!(granted.added_by(&moved), ["net_http localhost:8088"]);
    assert!(granted.added_by(&granted).is_empty());
}

/// RC-080-43 (S7): the preview of a plugin installed under another key says so, and installs
/// nothing; the key it was installed under previews as before.
#[test]
fn an_installed_plugin_under_another_key_is_shown_as_changed() {
    let installed = InstalledKeys::from_entries([(
        PLUGIN_ID.to_owned(),
        key_fingerprint(&signing_key(8).verifying_key()),
    )]);
    let verifier = PluginVerifier::new(true).with_installed_keys(installed.clone());
    for signed in [true, false] {
        let preview = preview_package(&package(signed), &verifier).expect("preview");
        assert_eq!(preview.key, KeyStatus::Changed, "signed: {signed}");
        assert!(!preview.installable(true));
    }
    let same = viewer_package(PLUGIN_ID, "1.3.0", KEY_ID, &signing_key(8), true);
    let preview = preview_package(&same, &verifier).expect("preview");
    assert_eq!(preview.key, KeyStatus::Untrusted);
}

/// RC-130-15: a key trusted under another id is shown with that id and asks for nothing; a
/// revoked one is shown as revoked, whatever id the package names.
#[test]
fn a_key_known_under_another_id_is_not_installable_and_names_the_id() {
    let verifier = PluginVerifier::new(true);
    verifier
        .trust_key("first-v1".to_owned(), signing_key(7).verifying_key())
        .expect("trust");
    let preview = preview_package(&package(true), &verifier).expect("preview");
    assert_eq!(preview.key, KeyStatus::OtherId);
    assert_eq!(preview.known_key_id.as_deref(), Some("first-v1"));
    assert!(!preview.installable(true));

    verifier
        .revoked_keys()
        .insert(&key_fingerprint(&signing_key(7).verifying_key()))
        .expect("revoke");
    let preview = preview_package(&package(true), &verifier).expect("preview");
    assert_eq!(preview.key, KeyStatus::Revoked);
    assert_eq!(preview.known_key_id, None);
}
