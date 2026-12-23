//! The manifest of a file system and of a connection: the tree, the form, the grants.

use crate::manifest::{PluginManifest, PluginType, describe_capability, parse_manifest, sign};
use crate::runtime::allowed_imports;
use crate::test_fixtures::{
    connection_manifest_text, content_manifest_text, filesystem_manifest_text,
};

fn parsed(text: &str) -> PluginManifest {
    parse_manifest(text.as_bytes()).expect("a valid manifest")
}

fn refused(text: &str) -> String {
    format!(
        "{:#}",
        parse_manifest(text.as_bytes()).expect_err("the manifest is refused")
    )
}

/// `text` with `from` replaced, which has to be there.
fn with(text: &str, from: &str, to: &str) -> String {
    assert!(text.contains(from), "no `{from}`");
    text.replace(from, to)
}

fn imports(manifest: &PluginManifest) -> Vec<String> {
    allowed_imports(manifest)
        .iter()
        .map(|name| {
            let name = name.strip_prefix("rcommander:plugin/").expect("ours");
            let (name, version) = name.split_once('@').expect("a version");
            assert_eq!(version, rc_plugin_api::API_VERSION);
            name.to_owned()
        })
        .collect()
}

#[test]
fn a_file_system_has_its_tree_and_no_way_out() {
    let manifest = parsed(&filesystem_manifest_text());
    assert_eq!(manifest.plugin_type, PluginType::Filesystem);
    assert_eq!(manifest.filesystem.as_ref().expect("tree").scheme, "memfs");
    assert_eq!(
        imports(&manifest),
        ["host", "types", "source", "sink", "ask"]
    );
    for grant in ["net_http = { entered = true }", "secrets = [\"key\"]"] {
        let text = with(
            &filesystem_manifest_text(),
            "[capabilities]\n",
            &format!("[capabilities]\n{grant}\n"),
        );
        assert!(refused(&text).contains("cannot be granted"), "{grant}");
    }
}

#[test]
fn a_connection_reaches_its_server_and_says_what_signs() {
    let manifest = parsed(&connection_manifest_text());
    assert_eq!(manifest.plugin_type, PluginType::Connection);
    assert_eq!(
        imports(&manifest),
        [
            "host",
            "types",
            "source",
            "sink",
            "ask",
            "connection",
            "http",
            "http-streams"
        ]
    );
    let grant = sign(&manifest).expect("readable").expect("granted");
    assert_eq!(
        grant.slots().collect::<Vec<_>>(),
        ["access_key", "secret_key", "session_token"]
    );
    assert_eq!(
        describe_capability(&manifest, "sign"),
        "sign aws-sigv4 s3: access_key, secret_key, session_token"
    );
}

#[test]
fn both_need_the_contract_that_has_their_world() {
    for text in [filesystem_manifest_text(), connection_manifest_text()] {
        let text = with(&text, rc_plugin_api::API_VERSION, "0.8.0");
        assert!(refused(&text).contains("0.9.0"), "{}", refused(&text));
    }
}

#[test]
fn a_scheme_is_short_plain_and_not_one_of_ours() {
    for scheme in [
        "",
        "x",
        "S3",
        "3s",
        "a-b",
        "a.b",
        "seventeenletters1",
        "sftp",
        "file",
        "wsl",
        "https",
        "archive",
    ] {
        let text = with(
            &filesystem_manifest_text(),
            "\"memfs\"",
            &format!("\"{scheme}\""),
        );
        assert!(refused(&text).contains("[filesystem] scheme"), "{scheme}");
    }
}

#[test]
fn a_feature_comes_with_what_it_needs() {
    for (features, why) in [
        ("\"append\"", "needs `write`"),
        ("\"mkdir\"", "needs `write`"),
        ("\"write\", \"rename_folders\"", "needs `rename`"),
        ("\"write\", \"write\"", "twice"),
        ("\"write\", \"append\", \"whole_writes\"", "one of them"),
    ] {
        let text = with(
            &filesystem_manifest_text(),
            "features = [\"write\", \"append\"]",
            &format!("features = [{features}]"),
        );
        assert!(
            refused(&text).contains(why),
            "{features}: {}",
            refused(&text)
        );
    }
    let text = with(
        &filesystem_manifest_text(),
        "features = [\"write\", \"append\"]",
        "features = [\"free_space\"]",
    );
    parsed(&text);
}

#[test]
fn a_signature_names_slots_and_a_field_the_manifest_has() {
    let text = connection_manifest_text();
    for (from, to, why) in [
        ("secret = \"secret_key\"", "secret = \"other\"", "no slot"),
        (
            "secret = \"secret_key\"",
            "secret = \"access_key\"",
            "twice",
        ),
        (
            "region = \"region\"",
            "region = \"zone\"",
            "a field of [connection]",
        ),
        ("aws-sigv4", "hmac", "[capabilities] sign"),
        ("service = \"s3\"", "service = \"s3/x\"", "service"),
        ("net_http = { entered = true }\n", "", "to reach its server"),
        (
            "{ key = \"bucket\" }",
            "{ key = \"access_key\" }",
            "secret slot as well",
        ),
        ("{ key = \"bucket\" }", "{ key = \"region\" }", "twice"),
        ("{ key = \"bucket\" }", "{ key = \"Bucket\" }", "plain name"),
    ] {
        let message = refused(&with(&text, from, to));
        assert!(message.contains(why), "{to}: {message}");
    }
}

#[test]
fn no_other_kind_has_these_sections() {
    let tree = "\n[filesystem]\nscheme = \"memfs\"\n";
    assert!(refused(&content_manifest_text(tree)).contains("[filesystem] section"));
    let form = format!("{}\n[connection]\n", filesystem_manifest_text());
    assert!(refused(&form).contains("[connection] section"));
}
