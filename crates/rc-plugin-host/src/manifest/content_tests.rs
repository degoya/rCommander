//! A content plugin's manifest: its section, its prefix, its contract, no grant.

use crate::manifest::{PluginType, parse_manifest};
use crate::test_fixtures::{compare_manifest_text, content_manifest, content_manifest_text};

fn refused(text: &str) -> String {
    format!(
        "{:#}",
        parse_manifest(text.as_bytes()).expect_err("the manifest is refused")
    )
}

#[test]
fn a_content_manifest_parses_with_its_prefix() {
    let manifest = content_manifest();
    assert_eq!(manifest.plugin_type, PluginType::Content);
    assert_eq!(manifest.content.expect("[content]").prefix, "test");
}

#[test]
fn a_value_has_two_seconds_unless_the_manifest_says_otherwise() {
    assert_eq!(content_manifest().timeout_milliseconds(), 1000);
    let text = content_manifest_text("").replace("timeout_milliseconds = 1000", "");
    let manifest = parse_manifest(text.as_bytes()).expect("a valid manifest");
    assert_eq!(manifest.timeout_milliseconds(), 2000);
}

#[test]
fn it_needs_the_contract_that_has_its_world() {
    let text = content_manifest_text("").replace(rc_plugin_api::API_VERSION, "0.7.0");
    assert!(refused(&text).contains("0.8.0"), "{}", refused(&text));
}

#[test]
fn it_needs_its_section_and_a_file_to_read() {
    let text = content_manifest_text("").replace("[content]\nprefix = \"test\"\n", "");
    assert!(refused(&text).contains("[content] section"));
    let text = content_manifest_text("").replace("extensions = [\"png\", \"jpg\"]", "");
    assert!(refused(&text).contains("[match]"));
}

#[test]
fn a_prefix_is_a_short_plain_name() {
    for prefix in ["", "Image", "with space", "a.b", "a-b", "seventeen_letters"] {
        let text = content_manifest_text("")
            .replace("prefix = \"test\"", &format!("prefix = \"{prefix}\""));
        assert!(refused(&text).contains("[content] prefix"), "{prefix}");
    }
    for prefix in ["i", "sixteen_letters_"] {
        let text = content_manifest_text("")
            .replace("prefix = \"test\"", &format!("prefix = \"{prefix}\""));
        assert!(parse_manifest(text.as_bytes()).is_ok(), "{prefix}");
    }
}

#[test]
fn it_carries_no_other_kinds_section_and_no_grant() {
    for (extra, why) in [
        ("\n[viewer]\noutputs = [\"text\"]\n", "[viewer]"),
        ("\n[packer]\nformat = \"tst\"\n", "only a packer"),
        ("\n[secrets]\ncheckout = true\n", "only a secret source"),
        (
            "\n[capabilities]\nnet_http = { loopback = 8087 }\n",
            "cannot be granted",
        ),
    ] {
        let refused = refused(&content_manifest_text(extra));
        assert!(refused.contains(why), "{refused}");
    }
}

#[test]
fn only_a_content_plugin_has_a_content_section() {
    let text = compare_manifest_text("\n[content]\nprefix = \"test\"\n");
    assert!(refused(&text).contains("only a content plugin"));
}
