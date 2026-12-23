//! The failures the host reports for a plugin, with their stable codes, and what a stopped call
//! becomes.
//!
//! Copied and adapted from rDownloader's `crates/rd-plugin-host/src/component/convert.rs`
//! (`component_failure`, `describe_component_error`) at commit 26c8592a6, with the codes of
//! `docs/plugins.md` ("Process model": `plugin_crashed`, `plugin_timed_out`, `plugin_out_of_fuel`,
//! `plugin_out_of_memory`, `plugin_denied`, plus `plugin_suspended`).

use rc_plugin_types::{Failure, FailureKind};

/// The host's failure codes; the window translates them.
pub mod codes {
    /// A trap: `unreachable`, a panic, an out-of-bounds access.
    pub const PLUGIN_CRASHED: &str = "plugin_crashed";
    /// The epoch deadline (or the caller's wall clock) ended the call.
    pub const PLUGIN_TIMED_OUT: &str = "plugin_timed_out";
    /// The call spent its instruction budget.
    pub const PLUGIN_OUT_OF_FUEL: &str = "plugin_out_of_fuel";
    /// The store asked for more memory than the manifest allows.
    pub const PLUGIN_OUT_OF_MEMORY: &str = "plugin_out_of_memory";
    /// The component imports an interface its manifest does not grant.
    pub const PLUGIN_DENIED: &str = "plugin_denied";
    /// Too many failures in a short time; the person resumes it.
    pub const PLUGIN_SUSPENDED: &str = "plugin_suspended";
    /// The caller stopped the call (Quick View moved on).
    pub const PLUGIN_CANCELLED: &str = "plugin_cancelled";
    /// The plugin answered something the host refuses (a duplicate output, a broken raster).
    pub const PLUGIN_BAD_OUTPUT: &str = "plugin_bad_output";
    /// The plugin wrote more than the output limit allows.
    pub const PLUGIN_OUTPUT_TOO_LARGE: &str = "plugin_output_too_large";
    /// One write larger than a window (1 MiB).
    pub const PLUGIN_WRITE_TOO_LARGE: &str = "plugin_write_too_large";
    /// The output's target could not be written.
    pub const PLUGIN_SINK_FAILED: &str = "plugin_sink_failed";
    /// The source could not be read.
    pub const PLUGIN_SOURCE_FAILED: &str = "plugin_source_failed";
    /// A handle this call was not given.
    pub const PLUGIN_UNKNOWN_HANDLE: &str = "plugin_unknown_handle";
    /// Not a component of this kind's world, or not one at all.
    pub const PLUGIN_INVALID: &str = "plugin_invalid";
    /// An earlier call of this session stopped; the document has to be opened again.
    pub const PLUGIN_SESSION_CLOSED: &str = "plugin_session_closed";
    /// The caller asked for an output the document does not offer.
    pub const PLUGIN_OUTPUT_NOT_OFFERED: &str = "plugin_output_not_offered";
    /// The caller asked for more than one call may carry (lines, page size, needle).
    pub const PLUGIN_REQUEST_TOO_LARGE: &str = "plugin_request_too_large";
    /// A tree node the plugin never handed out.
    pub const PLUGIN_UNKNOWN_NODE: &str = "plugin_unknown_node";
    /// The tree went deeper than the host follows.
    pub const PLUGIN_TREE_TOO_DEEP: &str = "plugin_tree_too_deep";
    /// The host itself could not set the call up.
    pub const PLUGIN_HOST_FAILED: &str = "plugin_host_failed";
    /// An `http` request to a target the manifest does not grant (RC-100-33).
    pub const PLUGIN_HTTP_DENIED: &str = "plugin_http_denied";
    /// The granted target did not answer: nothing listens, the connection broke, it timed out.
    pub const PLUGIN_HTTP_FAILED: &str = "plugin_http_failed";
    /// An HTTP answer larger than the manifest's `max_response_bytes`.
    pub const PLUGIN_HTTP_TOO_LARGE: &str = "plugin_http_too_large";
    /// One call's HTTP requests took longer than `runtime::HTTP_TIME_BUDGET` together.
    pub const PLUGIN_HTTP_TIME_BUDGET: &str = "plugin_http_time_budget";
    /// A `{{secret:<slot>}}` marker names a slot the source holds no value for (RC-100-39).
    pub const PLUGIN_SECRET_MISSING: &str = "plugin_secret_missing";
    /// A marker in the address, the body or a header that travels to third parties.
    pub const PLUGIN_SECRET_TARGET_NOT_ALLOWED: &str = "plugin_secret_target_not_allowed";
    /// The server refused a signed request because the clocks are too far apart (RC-130-09): the
    /// person sets the clock right, no key is wrong.
    pub const PLUGIN_CLOCK_WRONG: &str = "plugin_clock_wrong";
    /// The region the person entered is no name a signature can carry (RC-130-09).
    pub const PLUGIN_SIGN_REGION: &str = "plugin_sign_region";
    /// An inventory answered more hosts than the host takes (`MAX_HOSTS`, 10 000).
    pub const PLUGIN_INVENTORY_TOO_LARGE: &str = "plugin_inventory_too_large";
    /// A compare plugin answered more changes than the host takes (`MAX_CHANGES`, 10 000;
    /// RC-100-41).
    pub const PLUGIN_COMPARE_TOO_LARGE: &str = "plugin_compare_too_large";
    /// A packer announced or listed more entries than the archive limits take (RC-120-40).
    pub const PLUGIN_ARCHIVE_TOO_LARGE: &str = "plugin_archive_too_large";
    /// A packer asked for an entry or a file to pack the running call does not hold.
    pub const PLUGIN_ENTRY_NOT_ASKED: &str = "plugin_entry_not_asked";
    /// A packer asked for the sink of one entry twice.
    pub const PLUGIN_ENTRY_TWICE: &str = "plugin_entry_twice";
    /// A packer finished an entry at another length than its listing stated.
    pub const PLUGIN_ENTRY_LENGTH: &str = "plugin_entry_length";
    /// A packer's `extract` ended without finishing an entry it was asked for.
    pub const PLUGIN_ENTRY_UNFINISHED: &str = "plugin_entry_unfinished";
    /// A packer or a tree of files was asked for something its manifest's `features` do not name.
    pub const PLUGIN_FEATURE_MISSING: &str = "plugin_feature_missing";
    /// A tree of files answered a batch of more than 4096 entries, or a folder of more than the
    /// engine takes (RC-120-41).
    pub const PLUGIN_LISTING_TOO_LARGE: &str = "plugin_listing_too_large";
}

/// Longest trap reason kept as a parameter: one line, never a backtrace.
const MAX_REASON_CHARS: usize = 200;

/// A failure with a host code.
pub(crate) fn coded(kind: FailureKind, code: &str) -> Failure {
    Failure::coded(kind, code)
}

/// The host could not set a call up; `detail` goes to the log, not to the caller.
pub(crate) fn host_failed(detail: impl std::fmt::Display) -> Failure {
    tracing::warn!(%detail, "a plugin call could not be set up");
    coded(FailureKind::Other, codes::PLUGIN_HOST_FAILED)
}

/// The plugin's answer broke a rule; `what` names which.
pub(crate) fn bad_output(what: &str) -> Failure {
    coded(FailureKind::BadData, codes::PLUGIN_BAD_OUTPUT).with_param("what", what)
}

/// What a call that did not return becomes: `error` is Wasmtime's, `None` the caller's wall
/// clock. A cancelled call is the caller's doing, whatever stopped it.
pub(crate) fn stopped(error: Option<&wasmtime::Error>, cancelled: bool) -> Failure {
    if cancelled {
        return coded(FailureKind::Cancelled, codes::PLUGIN_CANCELLED);
    }
    let Some(error) = error else {
        return coded(FailureKind::Other, codes::PLUGIN_TIMED_OUT);
    };
    let (code, reason) = describe(error);
    coded(FailureKind::Other, code).with_param("reason", reason)
}

/// A stable code and one line: the trap reason matters to the person, the backtrace does not.
fn describe(error: &wasmtime::Error) -> (&'static str, String) {
    if error
        .downcast_ref::<crate::runtime::HttpTimeBudget>()
        .is_some()
    {
        return (
            codes::PLUGIN_HTTP_TIME_BUDGET,
            "HTTP time budget exhausted".to_owned(),
        );
    }
    if let Some(trap) = error.downcast_ref::<wasmtime::Trap>() {
        return match trap {
            wasmtime::Trap::OutOfFuel => (
                codes::PLUGIN_OUT_OF_FUEL,
                "compute budget (fuel) exhausted".to_owned(),
            ),
            wasmtime::Trap::Interrupt => {
                (codes::PLUGIN_TIMED_OUT, "time limit exceeded".to_owned())
            }
            wasmtime::Trap::UnreachableCodeReached => (
                codes::PLUGIN_CRASHED,
                "crashed (panic or unreachable)".to_owned(),
            ),
            other => (
                codes::PLUGIN_CRASHED,
                readable(&other.to_string(), MAX_REASON_CHARS),
            ),
        };
    }
    let reason = readable(&error.root_cause().to_string(), MAX_REASON_CHARS);
    // A refused memory growth (`StoreLimits::trap_on_grow_failure`) is an error of the limiter,
    // not a `Trap`, so what it says is the only way to tell it apart (rDownloader's reading).
    if reason.to_ascii_lowercase().contains("memory") {
        (codes::PLUGIN_OUT_OF_MEMORY, reason)
    } else {
        (codes::PLUGIN_CRASHED, reason)
    }
}

/// `text` clipped to `limit` characters, with control, zero-width and direction characters
/// spelled out (`\n`, `\u{202e}`): the person sees what the plugin sent, not what it would show.
///
/// The rule of `rc_engine::mcp_questions::readable` (RC-080-12), over the one list of such
/// characters, [`rc_rename::invisible`] (RC-080-43).
#[must_use]
pub fn readable(text: &str, limit: usize) -> String {
    let mut shown = String::with_capacity(text.len().min(limit + 16));
    for (kept, c) in text.chars().enumerate() {
        if kept == limit {
            shown.push('\u{2026}');
            break;
        }
        if matches!(c, '\r' | '\n' | '\t') {
            shown.extend(c.escape_default());
        } else if rc_rename::invisible(c) {
            shown.extend(c.escape_unicode());
        } else {
            shown.push(c);
        }
    }
    shown
}

#[cfg(test)]
#[path = "failure_tests.rs"]
mod tests;
