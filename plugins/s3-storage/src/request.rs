//! One request to the storage: sent, its answer judged, and sent again when that is safe.
//!
//! Only a request that may run twice is repeated after a failure that leaves open whether it ran
//! (a broken connection, a `500`). One that may not - a write that must not replace a file, a new
//! upload - is repeated only when the server said that it did nothing. The contract has no pause, so
//! repeats follow at once, and there are few of them.

use crate::answers;
use crate::errors::{HTTP_FAILED, of_server, stopped};
use crate::types::{Failure, FailureKind, Host, HttpResponse, Source};

/// How often one request is sent at most.
const TRIES: u32 = 3;

/// A request's headers.
pub(crate) type Headers = Vec<(String, String)>;

pub(crate) enum Body<'a> {
    Bytes(&'a [u8]),
    /// `length` bytes of the source from `offset`.
    Part(Source, u64, u64),
}

/// When a request may be sent again.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Repeat {
    /// It may run twice.
    Always,
    /// Only when the server did nothing.
    Undone,
}

pub(crate) struct Request<'a> {
    pub(crate) method: &'a str,
    pub(crate) url: &'a str,
    pub(crate) headers: Headers,
    pub(crate) body: Body<'a>,
    pub(crate) repeat: Repeat,
    /// Sent although the person stopped the job: only to clean up.
    pub(crate) unstoppable: bool,
}

impl<'a> Request<'a> {
    /// A request without headers and body that may run twice.
    pub(crate) fn new(method: &'a str, url: &'a str) -> Self {
        Self {
            method,
            url,
            headers: Headers::new(),
            body: Body::Bytes(&[]),
            repeat: Repeat::Always,
            unstoppable: false,
        }
    }
}

/// Why a request got no good answer.
#[derive(Clone, Debug)]
pub(crate) struct Refusal {
    pub(crate) failure: Failure,
    /// The HTTP status; 0 without an answer.
    pub(crate) status: u16,
    /// The server's code, empty without one.
    pub(crate) code: String,
    /// One of the tries may have been carried out.
    pub(crate) unsure: bool,
    /// Another try may get further.
    transient: bool,
}

impl Refusal {
    fn of_host(failure: Failure) -> Self {
        let lost = failure.kind == FailureKind::Io
            && failure.code().is_none_or(|code| code == HTTP_FAILED);
        Self {
            unsure: failure.kind != FailureKind::AccessDenied,
            failure,
            status: 0,
            code: String::new(),
            transient: lost,
        }
    }

    /// A condition of the request was not met: `If-None-Match`, `If-Match` or the copy's.
    pub(crate) fn unmet(&self) -> bool {
        self.status == 412 || self.code == "PreconditionFailed"
    }

    /// Another try may get further.
    pub(crate) fn transient(&self) -> bool {
        self.transient
    }

    /// The server does not know something in the request, such as a condition.
    pub(crate) fn unknown_to_server(&self) -> bool {
        self.status == 501
            || matches!(
                self.code.as_str(),
                "NotImplemented" | "InvalidArgument" | "InvalidRequest"
            )
    }
}

impl From<Failure> for Refusal {
    fn from(failure: Failure) -> Self {
        Self {
            failure,
            status: 0,
            code: String::new(),
            unsure: false,
            transient: false,
        }
    }
}

impl From<Refusal> for Failure {
    fn from(refusal: Refusal) -> Self {
        refusal.failure
    }
}

/// Sends `request`, again where that is safe, and answers the first good answer.
pub(crate) fn call(host: &mut dyn Host, request: &Request<'_>) -> Result<HttpResponse, Refusal> {
    let mut unsure = false;
    let mut tries = 0;
    loop {
        if !request.unstoppable && host.should_stop() {
            let mut refusal = Refusal::from(stopped());
            refusal.unsure = unsure;
            return Err(refusal);
        }
        tries += 1;
        let answer = match request.body {
            Body::Bytes(bytes) => host.http(request.method, request.url, &request.headers, bytes),
            Body::Part(src, offset, length) => host.send(
                request.method,
                request.url,
                &request.headers,
                src,
                offset,
                length,
            ),
        };
        let mut refusal = match answer {
            Ok(answer) => match refused(&answer) {
                None => return Ok(answer),
                Some(refusal) => refusal,
            },
            Err(failure) => Refusal::of_host(failure),
        };
        let again = refusal.transient && (request.repeat == Repeat::Always || !refusal.unsure);
        unsure |= refusal.unsure;
        if !again || tries == TRIES {
            refusal.unsure = unsure;
            return Err(refusal);
        }
    }
}

/// What is wrong with `answer`; `None` for a good one. A copy and the end of an upload may answer
/// `200` and carry the error in the body.
pub(crate) fn refused(answer: &HttpResponse) -> Option<Refusal> {
    let fine = (200..300).contains(&answer.status);
    let told = answers::error(&answer.body);
    if fine && told.is_none() {
        return None;
    }
    let (code, region) = told.unwrap_or_default();
    let region = region.or_else(|| header(answer, "x-amz-bucket-region").map(str::to_owned));
    let failure = of_server(answer.status, &code, region.as_deref());
    // The server says itself that it did nothing.
    let undone = matches!(
        code.as_str(),
        "SlowDown"
            | "ServiceUnavailable"
            | "TooManyRequests"
            | "RequestTimeout"
            | "ConditionalRequestConflict"
            | "OperationAborted"
    );
    let broken = !undone && (code == "InternalError" || matches!(answer.status, 500 | 502..=599));
    Some(Refusal {
        failure,
        status: answer.status,
        code,
        unsure: broken,
        transient: undone || broken || answer.status == 429,
    })
}

/// The value of the answer's header `name`.
pub(crate) fn header<'a>(answer: &'a HttpResponse, name: &str) -> Option<&'a str> {
    answer
        .headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.trim())
}

/// `If-None-Match: *` and what stands in for it where a server does not know it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Guard {
    /// The target may be replaced.
    Replace,
    /// The target must be new. `looked`: a look right before found nothing there; without that,
    /// a server that does not know the condition gets nothing written.
    Create { looked: bool },
}

/// Runs `attempt` with the headers and the repeat rule `guard` asks for. A target that is taken
/// is [`Refusal::unmet`].
pub(crate) fn guarded<T>(
    guard: Guard,
    mut attempt: impl FnMut(Headers, Repeat) -> Result<T, Refusal>,
) -> Result<T, Refusal> {
    let Guard::Create { looked } = guard else {
        return attempt(Headers::new(), Repeat::Always);
    };
    let condition = vec![("If-None-Match".to_owned(), "*".to_owned())];
    match attempt(condition, Repeat::Undone) {
        Err(refusal) if refusal.unknown_to_server() => {
            if looked {
                attempt(Headers::new(), Repeat::Undone)
            } else {
                Err(Failure::coded(
                    FailureKind::NotSupported,
                    crate::errors::codes::CREATE_UNSURE,
                )
                .into())
            }
        }
        other => other,
    }
}

#[cfg(test)]
#[path = "request_tests.rs"]
mod tests;
