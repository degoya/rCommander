//! What a server's refusal becomes: a code of `locales/`, in the person's language. The server's own
//! message is never passed on - it repeats the key id and the signature. A failure of the host has
//! its own code and goes on as it is.

use crate::types::{Failure, FailureKind};

/// The failure codes, each with its text in `locales/`.
pub mod codes {
    macro_rules! code {
        ($name:literal) => {
            concat!("01a2a06f-2ecc-7a82-9e77-36c7a1aa139f.", $name)
        };
    }

    /// The access key is unknown or the secret key does not fit it.
    pub const WRONG_KEY: &str = code!("wrong_key");
    /// The session token is expired or invalid.
    pub const BAD_TOKEN: &str = code!("bad_token");
    pub const NO_PERMISSION: &str = code!("no_permission");
    pub const NO_BUCKET: &str = code!("no_bucket");
    /// The form's bucket is no bucket name.
    pub const BAD_BUCKET: &str = code!("bad_bucket");
    /// `region`: the one the server names.
    pub const WRONG_REGION: &str = code!("wrong_region");
    /// The region or the address is wrong, and the server does not say what is right.
    pub const WRONG_ADDRESS: &str = code!("wrong_address");
    pub const CLOCK: &str = code!("clock");
    pub const SLOW_DOWN: &str = code!("slow_down");
    /// The object is in an archive class and has to be restored first.
    pub const ARCHIVED: &str = code!("archived");
    /// `status`: the HTTP status.
    pub const SERVER_ERROR: &str = code!("server_error");
    /// `code`: the server's code, or its HTTP status.
    pub const REFUSED: &str = code!("refused");
    pub const NOT_SUPPORTED: &str = code!("not_supported");
    /// The answer is no answer of S3, or breaks a limit.
    pub const BAD_ANSWER: &str = code!("bad_answer");
    /// The file is another one than when the reading or renaming began.
    pub const CHANGED: &str = code!("changed");
    pub const TOO_LARGE: &str = code!("too_large");
    /// Above what the server copies at once, which is what renaming a file is.
    pub const COPY_TOO_LARGE: &str = code!("copy_too_large");
    pub const KEY_TOO_LONG: &str = code!("key_too_long");
    pub const BAD_NAME: &str = code!("bad_name");
    /// Buckets are neither made nor removed here.
    pub const NO_BUCKETS: &str = code!("no_buckets");
    /// Neither the server nor a look can rule out that a file would be replaced.
    pub const CREATE_UNSURE: &str = code!("create_unsure");
    /// The server did not say whether the upload was completed.
    pub const UNCONFIRMED: &str = code!("unconfirmed");
    /// Renamed only half way: the copy is there, the original too.
    pub const SOURCE_LEFT: &str = code!("source_left");
    pub const RENAME_FOLDER: &str = code!("rename_folder");
    pub const NOT_EMPTY: &str = code!("not_empty");
}

/// The longest code or region of a server that is shown.
const MAX_SHOWN: usize = 64;

/// The person stopped the job or left the folder.
pub(crate) fn stopped() -> Failure {
    Failure::of(FailureKind::Cancelled)
}

/// An answer that is not S3's, or past a limit.
pub(crate) fn bad_answer() -> Failure {
    Failure::coded(FailureKind::BadData, codes::BAD_ANSWER)
}

pub(crate) fn changed() -> Failure {
    Failure::coded(FailureKind::Io, codes::CHANGED)
}

/// The contract's own code for a call of one version while another is there; rCommander has its text.
pub const VERSION_CHANGED: &str = "version.changed";

pub(crate) fn other_version() -> Failure {
    Failure::coded(FailureKind::Io, VERSION_CHANGED)
}

/// Nobody knows whether a file was written.
pub(crate) fn unconfirmed() -> Failure {
    Failure::coded(FailureKind::Io, codes::UNCONFIRMED)
}

/// A body that ended before all of it was there, or no answer at all: a broken connection.
pub(crate) fn cut_short() -> Failure {
    Failure::coded(FailureKind::Io, HTTP_FAILED)
}

pub(crate) fn exists() -> Failure {
    Failure::of(FailureKind::Exists)
}

/// `text` as a parameter: letters, digits, `-`, `_` and `.` only, so nothing a server writes there
/// can look like anything else; `None` when that leaves nothing or it is too long.
fn plain(text: &str) -> Option<&str> {
    let fine = !text.is_empty()
        && text.len() <= MAX_SHOWN
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'));
    fine.then_some(text)
}

/// The failure of an answer with `status`: `code` is the one in its XML, empty for a `HEAD`, which
/// has no body; `region` the one the server names.
pub(crate) fn of_server(status: u16, code: &str, region: Option<&str>) -> Failure {
    use FailureKind as Kind;
    match code {
        "InvalidAccessKeyId" | "SignatureDoesNotMatch" => {
            Failure::coded(Kind::AccessDenied, codes::WRONG_KEY)
        }
        "ExpiredToken" | "InvalidToken" | "TokenRefreshRequired" => {
            Failure::coded(Kind::AccessDenied, codes::BAD_TOKEN)
        }
        "AccessDenied" | "AllAccessDisabled" | "AccountProblem" => {
            Failure::coded(Kind::AccessDenied, codes::NO_PERMISSION)
        }
        "RequestTimeTooSkewed" | "RequestExpired" => Failure::coded(Kind::Other, codes::CLOCK),
        "NoSuchBucket" => Failure::coded(Kind::NotFound, codes::NO_BUCKET),
        "InvalidBucketName" => Failure::coded(Kind::BadData, codes::BAD_BUCKET),
        "NoSuchKey" => Failure::of(Kind::NotFound),
        "AuthorizationHeaderMalformed"
        | "PermanentRedirect"
        | "TemporaryRedirect"
        | "Redirect"
        | "IllegalLocationConstraintException" => wrong_region(region),
        "SlowDown" | "ServiceUnavailable" | "TooManyRequests" => {
            Failure::coded(Kind::Io, codes::SLOW_DOWN)
        }
        "InvalidObjectState" => Failure::coded(Kind::AccessDenied, codes::ARCHIVED),
        "NotImplemented" => Failure::coded(Kind::NotSupported, codes::NOT_SUPPORTED),
        "EntityTooLarge" => Failure::coded(Kind::NotSupported, codes::TOO_LARGE),
        "KeyTooLongError" => Failure::coded(Kind::NotSupported, codes::KEY_TOO_LONG),
        _ => of_status(status, code, region),
    }
}

/// The failure of a status whose code says nothing more, or is missing.
fn of_status(status: u16, code: &str, region: Option<&str>) -> Failure {
    use FailureKind as Kind;
    match status {
        301 | 302 | 307 | 308 => wrong_region(region),
        400 if code.is_empty() && region.is_some() => wrong_region(region),
        401 | 403 => Failure::coded(Kind::AccessDenied, codes::NO_PERMISSION),
        404 => Failure::of(Kind::NotFound),
        412 => changed(),
        429 | 503 => Failure::coded(Kind::Io, codes::SLOW_DOWN),
        501 => Failure::coded(Kind::NotSupported, codes::NOT_SUPPORTED),
        500..=599 => {
            Failure::coded(Kind::Io, codes::SERVER_ERROR).with("status", status.to_string())
        }
        _ => {
            let shown = plain(code).map_or_else(|| status.to_string(), str::to_owned);
            Failure::coded(Kind::Other, codes::REFUSED).with("code", shown)
        }
    }
}

fn wrong_region(region: Option<&str>) -> Failure {
    match region.and_then(plain) {
        Some(region) => {
            Failure::coded(FailureKind::Other, codes::WRONG_REGION).with("region", region)
        }
        None => Failure::coded(FailureKind::Other, codes::WRONG_ADDRESS),
    }
}

/// The host's code for a server that did not answer or a connection that broke.
pub(crate) const HTTP_FAILED: &str = "plugin_http_failed";
/// The host's code for a call whose requests took too long together.
pub(crate) const HTTP_TIME_BUDGET: &str = "plugin_http_time_budget";

#[cfg(test)]
#[path = "errors_tests.rs"]
mod tests;
