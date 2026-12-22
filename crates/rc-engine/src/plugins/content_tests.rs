//! What a content plugin's failure becomes for the columns. The columns themselves are tested
//! with a fake (`columns/content/`), the runtime in `rc-plugin-host`.

use super::*;

#[test]
fn a_cancelled_call_is_stopped_and_any_other_names_a_known_code() {
    let cancelled = Failure::coded(FailureKind::Other, codes::PLUGIN_CANCELLED);
    assert_eq!(read_error(&cancelled), ReadError::Stopped);
    assert_eq!(
        read_error(&Failure::new(FailureKind::Cancelled)),
        ReadError::Stopped
    );
    let timed_out = Failure::coded(FailureKind::Other, codes::PLUGIN_TIMED_OUT);
    assert_eq!(
        read_error(&timed_out),
        ReadError::Failed(codes::PLUGIN_TIMED_OUT)
    );
    let own = Failure::coded(FailureKind::BadData, "image.<script>");
    assert_eq!(
        read_error(&own),
        ReadError::Failed(PLUGIN_FAILED),
        "a plugin's own words reach no log line"
    );
}
