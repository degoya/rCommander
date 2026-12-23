use super::*;
use crate::errors::codes;
use crate::test_support::{Fake, Fault, error_body};

fn put(repeat: Repeat) -> Request<'static> {
    Request {
        repeat,
        ..Request::new("PUT", "/box/a")
    }
}

#[test]
fn what_may_run_twice_is_sent_again_a_few_times() {
    let mut fake = Fake::new();
    fake.fail("PUT", Fault::Lost);
    fake.fail("PUT", Fault::Answer(500, error_body("InternalError")));
    call(&mut fake, &put(Repeat::Always)).expect("the third try");
    assert_eq!(fake.requests.len(), 3);

    let mut fake = Fake::new();
    for _ in 0..10 {
        fake.fail("PUT", Fault::Answer(503, String::new()));
    }
    let refusal = call(&mut fake, &put(Repeat::Always)).expect_err("busy");
    assert_eq!(refusal.failure.code(), Some(codes::SLOW_DOWN));
    assert_eq!(fake.requests.len(), 3);
}

#[test]
fn what_may_not_run_twice_is_sent_again_only_when_nothing_was_done() {
    for fault in [Fault::Lost, Fault::Answer(500, String::new())] {
        let mut fake = Fake::new();
        fake.fail("PUT", fault);
        let refusal = call(&mut fake, &put(Repeat::Undone)).expect_err("one try");
        assert!(refusal.unsure);
        assert_eq!(fake.requests.len(), 1);
    }
    for code in ["SlowDown", "ConditionalRequestConflict"] {
        let mut fake = Fake::new();
        fake.fail("PUT", Fault::Answer(503, error_body(code)));
        call(&mut fake, &put(Repeat::Undone)).expect("the second try");
        assert_eq!(fake.requests.len(), 2);
    }
}

#[test]
fn a_refusal_is_not_repeated() {
    let mut fake = Fake::new();
    fake.fail(
        "PUT",
        Fault::Answer(403, error_body("SignatureDoesNotMatch")),
    );
    let refusal = call(&mut fake, &put(Repeat::Always)).expect_err("refused");
    assert_eq!(refusal.failure.code(), Some(codes::WRONG_KEY));
    assert!(!refusal.unsure);
    assert_eq!(fake.requests.len(), 1);
}

#[test]
fn a_stop_ends_the_repeats() {
    let mut fake = Fake::new();
    fake.stop_after = Some(1);
    fake.fail("PUT", Fault::Lost);
    let refusal = call(&mut fake, &put(Repeat::Always)).expect_err("stopped");
    assert_eq!(refusal.failure.kind, FailureKind::Cancelled);
    assert!(refusal.unsure);
    assert_eq!(fake.requests.len(), 1);
    let clean = Request {
        unstoppable: true,
        ..Request::new("DELETE", "/box/a")
    };
    call(&mut fake, &clean).expect("cleaning up goes on");
}

#[test]
fn an_error_inside_a_good_status_is_an_error() {
    let mut fake = Fake::new();
    fake.fail(
        "PUT",
        Fault::Answer(200, format!("  {}", error_body("AccessDenied"))),
    );
    let refusal = call(&mut fake, &put(Repeat::Undone)).expect_err("an error");
    assert_eq!(refusal.failure.code(), Some(codes::NO_PERMISSION));
}

#[test]
fn the_region_may_be_in_a_header() {
    let answer = HttpResponse {
        status: 301,
        headers: vec![("X-Amz-Bucket-Region".into(), "eu-west-1".into())],
        body: Vec::new(),
    };
    let refusal = refused(&answer).expect("a refusal");
    assert_eq!(refusal.failure.params["region"], "eu-west-1");
}
