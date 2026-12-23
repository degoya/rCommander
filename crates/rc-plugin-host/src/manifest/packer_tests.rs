//! A packer's manifest: its section, its format's name, its features, no grant.

use rc_plugin_api::packer::PackerFeature;

use crate::manifest::{PluginType, parse_manifest};
use crate::test_fixtures::{packer_manifest, packer_manifest_text};

fn refused(text: &str) -> String {
    format!(
        "{:#}",
        parse_manifest(text.as_bytes()).expect_err("the manifest is refused")
    )
}

#[test]
fn a_packer_manifest_parses_with_its_format_and_features() {
    let manifest = packer_manifest();
    assert_eq!(manifest.plugin_type, PluginType::Packer);
    let packer = manifest.packer.expect("[packer]");
    assert_eq!(packer.format, "tst");
    assert_eq!(packer.features.len(), 3);
}

#[test]
fn a_packer_without_features_only_reads() {
    let manifest =
        parse_manifest(packer_manifest_text("", "").as_bytes()).expect("a valid manifest");
    assert!(manifest.packer.expect("[packer]").features.is_empty());
}

#[test]
fn a_packer_needs_the_contract_that_has_its_world() {
    let text = packer_manifest_text("", "").replace(rc_plugin_api::API_VERSION, "0.6.0");
    assert!(refused(&text).contains("0.7.0"), "{}", refused(&text));
}

#[test]
fn a_packer_needs_its_section() {
    let text =
        packer_manifest_text("", "").replace("[packer]\nformat = \"tst\"\nfeatures = []\n", "");
    assert!(
        refused(&text).contains("[packer] section"),
        "{}",
        refused(&text)
    );
}

#[test]
fn a_built_in_format_is_never_a_plugins() {
    for format in super::BUILT_IN_FORMATS {
        let text = packer_manifest_text("", "")
            .replace("format = \"tst\"", &format!("format = \"{format}\""));
        assert!(refused(&text).contains("built in"), "{format}");
    }
}

#[test]
fn a_format_is_a_short_plain_name() {
    for format in [
        "a",
        "UPPER",
        "with space",
        "dotted.name",
        "seventeen_letters_",
    ] {
        let text = packer_manifest_text("", "")
            .replace("format = \"tst\"", &format!("format = \"{format}\""));
        assert!(refused(&text).contains("[packer] format"), "{format}");
    }
}

#[test]
fn a_feature_named_twice_or_unknown_is_refused() {
    let twice = packer_manifest_text(r#""pack", "pack""#, "");
    assert!(refused(&twice).contains("twice"));
    let unknown = packer_manifest_text(r#""multivolume""#, "");
    assert!(parse_manifest(unknown.as_bytes()).is_err());
}

#[test]
fn encrypt_is_refused_until_the_pack_dialog_asks_for_a_password() {
    let text = packer_manifest_text(r#""pack", "encrypt""#, "");
    assert!(refused(&text).contains("encrypt"));
}

/// RC-130-05: a level says how to write a new archive, so a packer that writes none has none.
#[test]
fn a_level_goes_with_packing() {
    let text = packer_manifest_text(r#""pack", "level""#, "");
    let manifest = parse_manifest(text.as_bytes()).expect("a valid manifest");
    let features = manifest.packer.expect("[packer]").features;
    assert_eq!(features, [PackerFeature::Pack, PackerFeature::Level]);
    for features in [r#""level""#, r#""modify", "delete", "level""#] {
        let text = packer_manifest_text(features, "");
        assert!(
            refused(&text).contains("without `pack`"),
            "{}",
            refused(&text)
        );
    }
}

#[test]
fn a_packer_is_granted_nothing() {
    let text = packer_manifest_text("", "\n[capabilities]\nnet_http = { loopback = 8087 }\n");
    assert!(refused(&text).contains("cannot be granted"));
}

#[test]
fn a_packer_claims_its_archives_in_match() {
    let text = packer_manifest_text("", "").replace("extensions = [\"tst\"]", "extensions = []");
    assert!(refused(&text).contains("[match]"));
}

#[test]
fn only_a_packer_has_a_packer_section() {
    let text = crate::test_fixtures::compare_manifest_text("\n[packer]\nformat = \"tst\"\n");
    assert!(refused(&text).contains("only a packer"));
}
