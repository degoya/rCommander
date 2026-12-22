//! What a hostile or broken content plugin tries (RC-120-42): values against their field's type,
//! lists of another length, a trap, a loop, a call that will not stop.

use std::{
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

use rc_plugin_api::content::{Answer, MAX_FIELDS, Value};
use rc_plugin_types::FailureKind;

use super::{
    ContentPlugin, ContentSession,
    tests::{code, file, first, flag, plugin},
};
use crate::{
    CANCEL_GRACE,
    failure::codes,
    testbed::{
        SPIN, TRAP,
        content::{BedAnswer, BedField, ContentBed, Export},
    },
};

async fn opened(
    bed: &ContentBed,
) -> (
    ContentPlugin,
    Vec<rc_plugin_api::content::Field>,
    ContentSession,
) {
    let plugin = plugin(bed);
    let fields = plugin.fields().await.expect("fields");
    let session = plugin.session().await.expect("a session");
    (plugin, fields, session)
}

#[tokio::test]
async fn a_broken_value_empties_its_own_cell_and_no_other() {
    let bed = ContentBed::new()
        .fields(&[
            BedField::new("a", "integer"),
            BedField::new("b", "float"),
            BedField::new("c", "text"),
            BedField::new("d", "integer"),
        ])
        .answers(&[
            BedAnswer::Text("not a number"),
            BedAnswer::Float(f64::NAN),
            BedAnswer::Text("one\nline\u{202e}"),
            BedAnswer::Integer(4),
        ]);
    let (plugin, fields, mut session) = opened(&bed).await;
    let wanted = [(0, 0), (1, 0), (2, 0), (3, 0)];
    let answers = session
        .get(file(b"x"), &fields, &wanted, false, flag())
        .await
        .expect("the list stands");
    for broken in &answers[..2] {
        let Answer::Failed(failure) = broken else {
            panic!("a broken value: {broken:?}");
        };
        assert_eq!(failure.kind, FailureKind::BadData);
    }
    assert_eq!(
        answers[2],
        Answer::Value(Value::Text("one\\nline\\u{202e}".to_owned()))
    );
    assert_eq!(answers[3], Answer::Value(Value::Integer(4)));
    assert!(!session.is_closed());
    assert!(!plugin.health().is_suspended());
}

#[tokio::test]
async fn a_list_of_another_length_is_refused_as_a_whole() {
    let (none, two): (&[BedAnswer<'_>], &[BedAnswer<'_>]) =
        (&[], &[BedAnswer::Integer(1), BedAnswer::Integer(2)]);
    for answers in [none, two] {
        let (_, fields, mut session) = opened(&ContentBed::new().answers(answers)).await;
        let refused = first(&mut session, &fields, b"x").await;
        assert_eq!(code(refused), codes::PLUGIN_BAD_OUTPUT);
        // It returned: the instance is whole, the next file is asked.
        assert!(!session.is_closed());
    }
}

#[tokio::test]
async fn a_flood_of_fields_or_a_key_that_is_none_refuses_the_list() {
    let names: Vec<String> = (0..=MAX_FIELDS).map(|index| format!("f{index}")).collect();
    let flood: Vec<BedField<'_>> = names
        .iter()
        .map(|name| BedField::new(name, "integer"))
        .collect();
    for fields in [
        flood,
        vec![BedField::new("Width", "integer")],
        vec![
            BedField::new("width", "integer"),
            BedField::new("width", "text"),
        ],
    ] {
        let plugin = plugin(&ContentBed::new().fields(&fields));
        assert_eq!(code(plugin.fields().await), codes::PLUGIN_BAD_OUTPUT);
    }
}

#[tokio::test]
async fn a_trap_fails_the_call_and_closes_the_session() {
    let (plugin, fields, mut session) = opened(&ContentBed::new().body(Export::Get, TRAP)).await;
    assert_eq!(
        code(first(&mut session, &fields, b"x").await),
        codes::PLUGIN_CRASHED
    );
    assert!(session.is_closed());
    assert_eq!(
        code(first(&mut session, &fields, b"x").await),
        codes::PLUGIN_SESSION_CLOSED
    );
    // The plugin itself goes on: the folder gets a new store.
    assert!(plugin.session().await.is_ok());
    let records = plugin.execution_log().records(&plugin.identity().id);
    assert_eq!(
        records
            .iter()
            .filter(|record| record.operation == "get")
            .count(),
        1,
        "the crash is filed, the closed session's refusal runs nothing"
    );
}

#[tokio::test]
async fn a_loop_ends_at_its_deadline() {
    let (_, fields, mut session) = opened(&ContentBed::new().body(Export::Get, SPIN)).await;
    let started = Instant::now();
    let stopped = code(first(&mut session, &fields, b"x").await);
    assert!(
        [codes::PLUGIN_TIMED_OUT, codes::PLUGIN_OUT_OF_FUEL].contains(&stopped.as_str()),
        "{stopped}"
    );
    assert!(started.elapsed() < Duration::from_secs(20));
    assert!(session.is_closed());
}

/// The person leaves the folder: the flag of this one call stops it, whatever the plugin does.
#[tokio::test]
async fn a_raised_flag_ends_a_call_that_ignores_it() {
    let (plugin, fields, mut session) = opened(&ContentBed::new().body(Export::Get, SPIN)).await;
    let stop = flag();
    stop.store(true, Ordering::Relaxed);
    let started = Instant::now();
    let refused = session
        .get(file(b"x"), &fields, &[(0, 0)], true, Arc::clone(&stop))
        .await
        .expect_err("stopped");
    assert_eq!(refused.kind, FailureKind::Cancelled);
    assert!(started.elapsed() >= CANCEL_GRACE);
    assert!(session.is_closed());
    assert!(!plugin.health().is_suspended());
}

/// A caller that drops a running `get` leaves the instance half-way through it.
#[tokio::test]
async fn a_dropped_call_closes_the_session() {
    let (_, fields, mut session) = opened(&ContentBed::new().body(Export::Get, SPIN)).await;
    let dropped = tokio::time::timeout(
        Duration::from_millis(50),
        first(&mut session, &fields, b"x"),
    )
    .await;
    assert!(dropped.is_err(), "the loop outlasts the wait");
    assert!(session.is_closed());
}

#[tokio::test]
async fn delayed_is_no_answer_once_slow_is_allowed() {
    let (_, fields, mut session) = opened(&ContentBed::new().answers(&[BedAnswer::Delayed])).await;
    let answers = session
        .get(file(b"x"), &fields, &[(0, 0)], true, flag())
        .await
        .expect("the list stands");
    assert!(
        matches!(&answers[0], Answer::Failed(failure) if failure.kind == FailureKind::BadData),
        "{answers:?}"
    );
}
