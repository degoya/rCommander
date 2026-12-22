//! The content kind (RC-120-42): a plugin names its fields, answers a file's values one per pair
//! asked for, says when one is slow, claims files by its `[match]`, and is refused where its
//! component is not what its manifest says. What a hostile one tries is in `hostile_tests.rs`.

use std::sync::{Arc, atomic::AtomicBool};

use rc_plugin_api::content::{Answer, Field, FieldType, Value};
use rc_plugin_types::{Failure, FailureKind};

use super::{ContentOptions, ContentPlugin, ContentSession};
use crate::{
    BytesSource, SourceReader,
    failure::codes,
    manifest::parse_manifest,
    test_fixtures::{
        content_manifest, content_manifest_text, packer_manifest_text, viewer_manifest_text,
    },
    testbed::{
        Testbed,
        compare::CompareBed,
        content::{BedAnswer, BedField, ContentBed, Export, NOT_SUPPORTED},
        packer::PackerBed,
    },
};

pub(super) fn plugin(bed: &ContentBed) -> ContentPlugin {
    ContentPlugin::new(&content_manifest(), &bed.build(), ContentOptions::default())
        .expect("a content plugin")
}

pub(super) fn file(bytes: &[u8]) -> Arc<dyn SourceReader> {
    Arc::new(BytesSource::new("picture.png", bytes.to_vec()))
}

pub(super) fn flag() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(false))
}

/// `get` of the first field, slow values not allowed.
pub(super) async fn first(
    session: &mut ContentSession,
    fields: &[Field],
    bytes: &[u8],
) -> Result<Vec<Answer>, Failure> {
    session
        .get(file(bytes), fields, &[(0, 0)], false, flag())
        .await
}

pub(super) fn code<T>(result: Result<T, Failure>) -> String {
    match result {
        Ok(_) => "ok".to_owned(),
        Err(failure) => failure.code.unwrap_or_default(),
    }
}

#[tokio::test]
async fn a_plugin_names_its_fields() {
    let bed = ContentBed::new().fields(&[
        BedField {
            units: &["px", "cm"],
            descending: true,
            ..BedField::new("width", "integer")
        },
        BedField {
            choices: &["portrait", "landscape"],
            ..BedField::new("orientation", "choice")
        },
        BedField::new("title", "text"),
    ]);
    let plugin = plugin(&bed);
    assert_eq!(plugin.identity().plugin_type, "content");
    assert_eq!(plugin.prefix(), "test");
    let fields = plugin.fields().await.expect("fields");
    assert_eq!(fields.len(), 3);
    assert_eq!(fields[0].name, "width");
    assert_eq!(fields[0].field_type, FieldType::Integer);
    assert_eq!(fields[0].units, ["px", "cm"]);
    assert!(fields[0].descending);
    assert_eq!(fields[1].field_type, FieldType::Choice);
    assert_eq!(fields[1].choices, ["portrait", "landscape"]);
    assert_eq!(fields[2].field_type, FieldType::Text);
    assert!(!fields[2].descending);
}

#[tokio::test]
async fn every_type_of_value_arrives_in_the_order_asked() {
    let bed = ContentBed::new()
        .fields(&[
            BedField::new("a", "integer"),
            BedField::new("b", "float"),
            BedField::new("c", "date"),
            BedField::new("d", "time"),
            BedField::new("e", "datetime"),
            BedField::new("f", "boolean"),
            BedField {
                choices: &["one", "two"],
                ..BedField::new("g", "choice")
            },
            BedField::new("h", "text"),
        ])
        .answers(&[
            BedAnswer::Integer(-7),
            BedAnswer::Float(1.5),
            BedAnswer::Date("2025-11-19"),
            BedAnswer::Time("10:00:00"),
            BedAnswer::Datetime("2025-11-19T10:00:00+00:00"),
            BedAnswer::Boolean(true),
            BedAnswer::Choice(1),
            BedAnswer::Text("hello"),
        ]);
    let plugin = plugin(&bed);
    let fields = plugin.fields().await.expect("fields");
    let mut session = plugin.session().await.expect("a session");
    let wanted: Vec<(u32, u32)> = (0..8).map(|field| (field, 0)).collect();
    let answers = session
        .get(file(b"x"), &fields, &wanted, false, flag())
        .await
        .expect("answers");
    assert_eq!(
        answers,
        [
            Value::Integer(-7),
            Value::Float(1.5),
            Value::Date("2025-11-19".to_owned()),
            Value::Time("10:00:00".to_owned()),
            Value::Datetime("2025-11-19T10:00:00+00:00".to_owned()),
            Value::Boolean(true),
            Value::Choice(1),
            Value::Text("hello".to_owned()),
        ]
        .map(Answer::Value)
    );
}

#[tokio::test]
async fn one_session_reads_file_after_file() {
    let plugin = plugin(&ContentBed::new().first_byte());
    let fields = plugin.fields().await.expect("fields");
    let mut session = plugin.session().await.expect("a session");
    for byte in *b"abc" {
        assert_eq!(
            first(&mut session, &fields, &[byte]).await.expect("read"),
            [Answer::Value(Value::Integer(i64::from(byte)))]
        );
    }
    assert!(!session.is_closed());
}

#[tokio::test]
async fn a_slow_value_is_delayed_until_slow_is_allowed() {
    let plugin = plugin(&ContentBed::new().slow(&[BedAnswer::Delayed], &[BedAnswer::Integer(9)]));
    let fields = plugin.fields().await.expect("fields");
    let mut session = plugin.session().await.expect("a session");
    assert_eq!(
        first(&mut session, &fields, b"x").await.expect("answered"),
        [Answer::Delayed]
    );
    let slow = session
        .get(file(b"x"), &fields, &[(0, 0)], true, flag())
        .await
        .expect("answered");
    assert_eq!(slow, [Answer::Value(Value::Integer(9))]);
}

#[tokio::test]
async fn a_file_without_a_value_and_one_the_plugin_refuses_are_told_apart() {
    let bed = ContentBed::new()
        .fields(&[
            BedField::new("width", "integer"),
            BedField::new("height", "integer"),
        ])
        .answers(&[
            BedAnswer::Empty,
            BedAnswer::Failed(NOT_SUPPORTED, "test.interlaced"),
        ]);
    let plugin = plugin(&bed);
    let fields = plugin.fields().await.expect("fields");
    let mut session = plugin.session().await.expect("a session");
    let answers = session
        .get(file(b"x"), &fields, &[(0, 0), (1, 0)], false, flag())
        .await
        .expect("answered");
    assert_eq!(answers[0], Answer::Empty);
    let Answer::Failed(failure) = &answers[1] else {
        panic!("a refusal: {answers:?}");
    };
    assert_eq!(failure.kind, FailureKind::NotSupported);
    assert_eq!(failure.code(), Some("test.interlaced"));
}

/// A field or a unit the plugin does not have is the caller's mistake: nothing runs, nothing is
/// filed. Neither is a value read well, one call per file of a folder.
#[tokio::test]
async fn only_what_goes_wrong_is_filed() {
    let plugin = plugin(&ContentBed::new());
    let fields = plugin.fields().await.expect("fields");
    let mut session = plugin.session().await.expect("a session");
    for wanted in [(1, 0), (0, 1), (u32::MAX, 0)] {
        let refused = session
            .get(file(b"x"), &fields, &[wanted], false, flag())
            .await;
        assert_eq!(code(refused), codes::PLUGIN_OUTPUT_NOT_OFFERED);
    }
    let nothing = session.get(file(b"x"), &fields, &[], false, flag()).await;
    assert!(nothing.expect("nothing asked").is_empty());
    assert!(first(&mut session, &fields, b"x").await.is_ok());
    let operations: Vec<_> = plugin
        .execution_log()
        .records(&plugin.identity().id)
        .iter()
        .map(|record| record.operation)
        .collect();
    assert_eq!(operations, ["fields", "session"]);
}

#[test]
fn it_claims_files_by_its_match_and_size() {
    let plugin = plugin(&ContentBed::new());
    assert!(plugin.claims("Photo.PNG", &[], 10));
    assert!(!plugin.claims("Photo.PNG", &[], 1001));
    assert!(!plugin.claims("notes.txt", &[], 10));
}

#[test]
fn a_component_of_another_world_is_no_content_plugin() {
    let refused = ContentPlugin::new(
        &content_manifest(),
        &CompareBed::new().build(),
        ContentOptions::default(),
    )
    .err()
    .expect("refused");
    assert_eq!(refused.code(), Some(codes::PLUGIN_INVALID));
}

/// `settings` is an import like any other: refused without a `[[settings]]` row, and with one
/// the plugin reads its value.
#[test]
fn settings_are_imported_only_when_declared() {
    let bed = ContentBed::new().body(
        Export::Get,
        "(call $setting (i32.const 0) (i32.const 0) (i32.const 12320)) unreachable",
    );
    let component = bed.build();
    let refused =
        ContentPlugin::new(&content_manifest(), &component, ContentOptions::default()).err();
    assert_eq!(refused.expect("refused").code(), Some(codes::PLUGIN_DENIED));
    let declared = parse_manifest(content_manifest_text(crate::test_fixtures::SETTINGS).as_bytes())
        .expect("a valid manifest");
    assert!(ContentPlugin::new(&declared, &component, ContentOptions::default()).is_ok());
}

/// The step to 0.8.0 is additive: a viewer and a packer built against 0.7.0 load and answer.
#[tokio::test]
async fn plugins_built_against_the_contract_before_still_run() {
    let before = "0.7.0";
    let viewer = viewer_manifest_text(&["text"], "")
        .replace("api_version = \"0.1.0\"", "api_version = \"0.7.0\"");
    let viewer = crate::ViewerPlugin::new(
        &parse_manifest(viewer.as_bytes()).expect("a viewer's manifest"),
        &Testbed::new().contract(before).build(),
        crate::ViewerOptions::default(),
    )
    .expect("a 0.7.0 viewer loads");
    assert!(viewer.probe(file(b"x")).await.expect("probed"));

    let packer = packer_manifest_text("", "").replace(rc_plugin_api::API_VERSION, before);
    let packer = crate::PackerPlugin::new(
        &parse_manifest(packer.as_bytes()).expect("a packer's manifest"),
        &PackerBed::new().contract(before).build(),
        crate::PackerOptions::default(),
    )
    .expect("a 0.7.0 packer loads");
    let mut archive = packer
        .open(file(b"x"), None, 10, flag())
        .await
        .expect("opened");
    assert!(archive.list().await.expect("listed").is_empty());
}
