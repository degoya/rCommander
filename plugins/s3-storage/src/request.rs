//! One request to the storage: sent, its answer judged, and sent again when that is safe.
//!
//! Only a request that may run twice is repeated after a failure that leaves open whether it ran
//! (a broken connection, a `500`). One that may not - a write that must not replace a file, a new
//! upload - is repeated only when the server said that it did nothing. The contract has no pause, so
//! repeats follow at once, and there are few of them.

use crate::answers;
use crate::errors::{
    HTTP_FAILED, HTTP_TIME_BUDGET, codes, cut_short, exists, of_server, other_version, stopped,
    unconfirmed,
};
use crate::object::look;
use crate::path::Place;
use crate::types::{Failure, FailureKind, Host, HttpResponse, Source};
use crate::versions::{Version, still};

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
    /// Not here: whoever sends it looks before every try.
    Never,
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
    /// One of them got no answer at all: the connection broke.
    pub(crate) lost: bool,
    /// Another try may get further.
    transient: bool,
}

impl Refusal {
    fn of_host(failure: Failure) -> Self {
        let lost = failure.kind == FailureKind::Io
            && failure.code().is_none_or(|code| code == HTTP_FAILED);
        let late = failure.code() == Some(HTTP_TIME_BUDGET);
        Self {
            unsure: failure.kind != FailureKind::AccessDenied,
            failure,
            status: 0,
            code: String::new(),
            lost: lost || late,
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

    /// The server does not know something in the request, which with a condition is the condition. A
    /// general `400` says nothing of the kind and is a refusal.
    pub(crate) fn unknown_to_server(&self) -> bool {
        self.status == 501 || self.code == "NotImplemented"
    }
}

impl From<Failure> for Refusal {
    fn from(failure: Failure) -> Self {
        Self {
            failure,
            status: 0,
            code: String::new(),
            unsure: false,
            lost: false,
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
    let (mut unsure, mut lost) = (false, false);
    let mut tries = 0;
    loop {
        if !request.unstoppable && host.should_stop() {
            let mut refusal = Refusal::from(stopped());
            refusal.unsure = unsure;
            refusal.lost = lost;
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
        let again = refusal.transient
            && match request.repeat {
                Repeat::Always => true,
                Repeat::Undone => !refusal.unsure,
                Repeat::Never => false,
            };
        unsure |= refusal.unsure;
        lost |= refusal.lost;
        if !again || tries == TRIES {
            refusal.unsure = unsure;
            refusal.lost = lost;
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
        lost: false,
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

/// `If-None-Match: *` or `If-Match`, and what stands in for it where a server does not know it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Guard<'a> {
    /// The target may be replaced.
    Replace,
    /// The target must be new. `looked`: a look right before found nothing there; without that,
    /// a server that does not know the condition gets nothing written.
    Create { looked: bool },
    /// The target must be this version, which a look right before found there.
    Same(Version<&'a str>),
}

impl Guard<'_> {
    /// What a write under this condition failed with. After a try nobody knows the end of, a
    /// refusal of [`Self::Same`] may be about the file that try wrote itself. Nothing the server
    /// says proves it - an `ETag` is no checksum - so it is left open.
    pub(crate) fn failure(self, refusal: Refusal) -> Failure {
        let unmet = refusal.unmet();
        let another = unmet
            || refusal.failure == other_version()
            || refusal.failure.kind == FailureKind::NotFound;
        match self {
            Self::Same(_) if refusal.unsure && another => unconfirmed(),
            Self::Same(_) if unmet => other_version(),
            Self::Replace | Self::Create { .. } if unmet => exists(),
            _ => refusal.failure,
        }
    }

    /// [`Self::failure`] of a write to a file. Where nobody knows its end because the connection
    /// broke, that is what is said: rCommander waits for it, looks what is there by then and
    /// compares the contents, which this side cannot.
    pub(crate) fn failure_of_write(self, refusal: Refusal) -> Failure {
        let lost = refusal.lost;
        match self.failure(refusal) {
            open if lost && open == unconfirmed() => cut_short(),
            failure => failure,
        }
    }
}

/// Runs `attempt` for the target at `place` (`path` in the tree) with the headers and the repeat
/// rule `guard` asks for. A target that is taken, or another version, is [`Refusal::unmet`]. Without
/// the condition, which not every server knows, nothing is sent but right after a look.
pub(crate) fn guarded<T>(
    host: &mut dyn Host,
    (place, path): (&Place, &str),
    guard: Guard<'_>,
    mut attempt: impl FnMut(&mut dyn Host, Headers, Repeat) -> Result<T, Refusal>,
) -> Result<T, Refusal> {
    let looked = match guard {
        Guard::Replace => return attempt(host, Headers::new(), Repeat::Always),
        Guard::Same(version) => return over(host, place, version, attempt),
        Guard::Create { looked } => looked,
    };
    let new = vec![("If-None-Match".to_owned(), "*".to_owned())];
    let mut refusal = match attempt(host, new, Repeat::Undone) {
        Err(refusal) if refusal.unknown_to_server() => refusal,
        other => return other,
    };
    let (unsure, lost) = (refusal.unsure, refusal.lost);
    let refused = |failure: Failure| Refusal {
        unsure,
        lost,
        ..Refusal::from(failure)
    };
    let blind = || Failure::coded(FailureKind::NotSupported, codes::CREATE_UNSURE);
    if !looked {
        return Err(refused(blind()));
    }
    for _ in 0..TRIES {
        if look(host, path).map_err(refused)? != (Guard::Create { looked: true }) {
            return Err(refused(blind()));
        }
        refusal = match attempt(host, Headers::new(), Repeat::Never) {
            Ok(done) => return Ok(done),
            Err(refusal) => refusal,
        };
        if !refusal.transient || refusal.unsure {
            break;
        }
    }
    refusal.unsure |= unsure;
    refusal.lost |= lost;
    Err(refusal)
}

/// [`guarded`] over `version`, looked at right before. With the condition a try may be repeated
/// whatever became of it, since a server that keeps it lets no second one through; the look between
/// two is for one that ignores it, and says whether the first arrived. Without it, only one that did
/// nothing is repeated.
fn over<T>(
    host: &mut dyn Host,
    place: &Place,
    version: Version<&str>,
    mut attempt: impl FnMut(&mut dyn Host, Headers, Repeat) -> Result<T, Refusal>,
) -> Result<T, Refusal> {
    let mut conditional = true;
    let (mut unsure, mut lost) = (false, false);
    let mut tries = 0;
    loop {
        let headers = match conditional {
            true => vec![("If-Match".to_owned(), version.0.to_owned())],
            false => Headers::new(),
        };
        let mut refusal = match attempt(host, headers, Repeat::Never) {
            Ok(done) => return Ok(done),
            Err(refusal) => refusal,
        };
        tries += 1;
        let again = if conditional && refusal.unknown_to_server() {
            conditional = false;
            true
        } else {
            refusal.transient && tries < TRIES && (conditional || !refusal.unsure)
        };
        unsure |= refusal.unsure;
        lost |= refusal.lost;
        if !again {
            refusal.unsure = unsure;
            refusal.lost = lost;
            return Err(refusal);
        }
        if let Err(failure) = still(host, place, version) {
            let mut refusal = Refusal::from(failure);
            refusal.unsure = unsure;
            refusal.lost = lost;
            return Err(refusal);
        }
    }
}

#[cfg(test)]
#[path = "request_tests.rs"]
mod tests;
