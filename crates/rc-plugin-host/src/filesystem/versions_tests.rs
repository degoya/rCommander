//! The version of a file (contract 0.10.0, RC-130-13): asked and handed back as it was given, held
//! to its form, and never asked of a plugin built before.

use std::sync::Arc;

use rc_plugin_api::filesystem::{MAX_VERSION_CHARS, VERSION_CHANGED, is_version_changed};
use rc_plugin_types::{Failure, FailureKind};

use super::{
    FilesystemOptions, FilesystemPlugin,
    tests::{ALL, nobody, open, plugin, plugin_with},
};
use crate::{
    BytesSource, MemorySink, SourceReader,
    failure::codes,
    manifest::parse_manifest,
    test_fixtures::filesystem_manifest_text,
    testbed::{
        TRAP, err_failure,
        filesystem::{Export, FilesystemBed, ok_version, write_out_version},
        ok_unit,
    },
};

/// The WIT enum index of `failure-kind`'s `io`.
const IO: u8 = 7;
/// The exports of contract 0.10.0.
const VERSIONED: [Export; 5] = [
    Export::StatVersion,
    Export::ReadVersion,
    Export::WriteVersion,
    Export::RenameVersion,
    Export::RemoveVersion,
];

fn hello() -> Arc<dyn SourceReader> {
    Arc::new(BytesSource::new("a.txt", b"hello".to_vec()))
}

/// Traps unless the flattened parameters `at`, `at + 1` are the version `v1`.
fn expecting_v1(at: u32) -> String {
    format!(
        "(if (i32.or (i32.ne (local.get {}) (i32.const 2)) \
         (i32.ne (i32.load16_u (local.get {at})) (i32.const 0x3176))) (then unreachable))\n",
        at + 1
    )
}

async fn version_of(bytes: &[u8]) -> Result<Option<String>, Failure> {
    let mut bed = FilesystemBed::new();
    let version = bed.data(bytes);
    let bed = bed.body(Export::StatVersion, ok_version(version));
    let mut session = open(&plugin(&bed)).await;
    session.stat_version(&nobody(), "/a").await
}

#[tokio::test]
async fn a_version_is_handed_back_as_it_was_given() {
    let mut bed = FilesystemBed::new();
    let hello_bytes = bed.data(b"hello");
    let v1 = bed.data(b"v1");
    let bed = bed
        .body(Export::StatVersion, ok_version(v1))
        .body(
            Export::ReadVersion,
            format!(
                "{}{}\n{}",
                expecting_v1(2),
                write_out_version(0, hello_bytes),
                ok_unit()
            ),
        )
        .body(
            Export::WriteVersion,
            format!("{}{}", expecting_v1(2), ok_unit()),
        )
        .body(
            Export::RenameVersion,
            format!("{}{}", expecting_v1(4), ok_unit()),
        )
        .body(
            Export::RemoveVersion,
            format!("{}{}", expecting_v1(2), ok_unit()),
        );
    let mut session = open(&plugin(&bed)).await;
    let asker = nobody();
    assert!(session.knows_versions());
    let version = session
        .stat_version(&asker, "/a")
        .await
        .expect("asked")
        .expect("known");
    assert_eq!(version, "v1");
    let sink = MemorySink::new();
    let read = session
        .read_version(&asker, "/a", &version, 0, 9, Box::new(sink.clone()))
        .await
        .expect("read");
    assert_eq!((read, sink.contents()), (5, b"hello".to_vec()));
    session
        .write_version(&asker, "/a", &version, hello())
        .await
        .expect("written");
    session
        .rename_version(&asker, "/b", "/a", &version)
        .await
        .expect("renamed");
    session
        .remove_version(&asker, "/a", &version)
        .await
        .expect("removed");
}

#[tokio::test]
async fn not_known_is_an_answer() {
    let mut session = open(&plugin(&FilesystemBed::new())).await;
    let version = session.stat_version(&nobody(), "/a").await.expect("asked");
    assert_eq!(version, None);
}

/// The plugin claims to know the version, so a broken one is an error and not "not known".
#[tokio::test]
async fn a_version_of_no_allowed_form_is_bad_output() {
    let longest = vec![b'x'; MAX_VERSION_CHARS];
    let taken = version_of(&longest).await.expect("just fits");
    assert_eq!(taken.map(|version| version.len()), Some(MAX_VERSION_CHARS));
    let spaced = version_of(b"\"a b~\"").await.expect("printable");
    assert_eq!(spaced.as_deref(), Some("\"a b~\""));
    let too_long = vec![b'x'; MAX_VERSION_CHARS + 1];
    for hostile in [
        &b""[..],
        &too_long,
        b"a\nb",
        b"a\x00",
        b"a\x7f",
        "v\u{e9}".as_bytes(),
        "\u{202e}v".as_bytes(),
    ] {
        let refused = version_of(hostile).await.expect_err("no version");
        assert_eq!(refused.code(), Some(codes::PLUGIN_BAD_OUTPUT));
        assert_eq!(
            refused.params.get("what").map(String::as_str),
            Some("version")
        );
        assert_eq!(refused.params.len(), 1, "the version is not named");
    }
}

/// An answer like `not-found`: the session goes on and no record is filed.
#[tokio::test]
async fn another_version_is_an_answer() {
    let mut bed = FilesystemBed::new();
    let code = bed.data(VERSION_CHANGED.as_bytes());
    for export in &VERSIONED[1..] {
        bed = bed.body(*export, err_failure(IO, code));
    }
    let plugin = plugin(&bed);
    let mut session = open(&plugin).await;
    let asker = nobody();
    let sink = Box::new(MemorySink::new());
    let read = session.read_version(&asker, "/a", "v1", 0, 1, sink).await;
    let changed = [
        read.map(|_| ()),
        session.write_version(&asker, "/a", "v1", hello()).await,
        session.rename_version(&asker, "/b", "/a", "v1").await,
        session.remove_version(&asker, "/a", "v1").await,
    ];
    for result in changed {
        let failed = result.expect_err("another version");
        assert_eq!(failed.kind, FailureKind::Io);
        assert!(is_version_changed(&failed), "{failed:?}");
    }
    assert!(!session.is_closed());
    let records = plugin.execution_log().records(&plugin.identity().id);
    assert_eq!(records.len(), 1, "only `open`");
}

#[tokio::test]
async fn a_version_is_read_by_the_rules_of_a_read() {
    let mut bed = FilesystemBed::new();
    let long = bed.data(b"hello!");
    let bed = bed.body(
        Export::ReadVersion,
        format!("{}\n{}", write_out_version(0, long), ok_unit()),
    );
    let mut session = open(&plugin(&bed)).await;
    let refused = session
        .read_version(&nobody(), "/a", "v1", 0, 5, Box::new(MemorySink::new()))
        .await
        .expect_err("a byte too many");
    assert_eq!(refused.code(), Some(codes::PLUGIN_OUTPUT_TOO_LARGE));
}

/// The features hold for the calls about a version as well.
#[tokio::test]
async fn a_read_only_tree_changes_no_version() {
    let mut bed = FilesystemBed::new();
    for export in &VERSIONED[2..] {
        bed = bed.body(*export, TRAP);
    }
    let mut session = open(&plugin_with("", &bed)).await;
    let asker = nobody();
    for (refused, feature) in [
        (
            session.write_version(&asker, "/a", "v1", hello()).await,
            "write",
        ),
        (
            session.rename_version(&asker, "/b", "/a", "v1").await,
            "rename",
        ),
        (session.remove_version(&asker, "/a", "v1").await, "delete"),
    ] {
        let refused = refused.expect_err(feature);
        assert_eq!(refused.code(), Some(codes::PLUGIN_FEATURE_MISSING));
        assert_eq!(
            refused.params.get("feature").map(String::as_str),
            Some(feature)
        );
    }
    assert!(!session.is_closed());
}

fn manifest_of(api_version: &str) -> crate::manifest::PluginManifest {
    let text = filesystem_manifest_text()
        .replace(r#""write", "append""#, ALL)
        .replace(rc_plugin_api::API_VERSION, api_version);
    parse_manifest(text.as_bytes()).expect("a manifest")
}

/// A plugin built against 0.9.0 has none of the exports: it runs as before, its version not known.
#[tokio::test]
async fn an_earlier_plugin_is_not_asked() {
    let component = FilesystemBed::new().contract("0.9.0").build();
    let plugin = FilesystemPlugin::new(
        &manifest_of("0.9.0"),
        &component,
        FilesystemOptions::default(),
    )
    .expect("a 0.9.0 tree");
    let mut session = open(&plugin).await;
    let asker = nobody();
    assert!(!session.knows_versions());
    assert_eq!(session.stat_version(&asker, "/a").await, Ok(None));
    session.stat(&asker, "/").await.expect("the root");
    session.remove_file(&asker, "/a").await.expect("removed");
    let refused = session
        .remove_version(&asker, "/a", "v1")
        .await
        .expect_err("not in its contract");
    assert_eq!(refused.code(), Some(codes::PLUGIN_FEATURE_MISSING));
    assert!(!session.is_closed());
}

/// A manifest cannot claim a contract its component is not of.
#[test]
fn a_component_of_the_contract_before_is_refused_under_the_new_one() {
    let component = FilesystemBed::new().contract("0.9.0").build();
    let refused = FilesystemPlugin::new(
        &manifest_of(rc_plugin_api::API_VERSION),
        &component,
        FilesystemOptions::default(),
    )
    .err()
    .expect("refused");
    // It imports the interfaces of the contract before, which this manifest does not grant.
    assert_eq!(refused.code(), Some(codes::PLUGIN_DENIED));
}
