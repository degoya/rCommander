//! Multipart uploads: begun, filled, completed - or aborted. The parts of an upload that is neither
//! completed nor aborted are listed nowhere and paid for, so every way out of [`run`] but success
//! goes through [`S3::abandon`].

use crate::S3;
use crate::answers;
use crate::errors::codes;
use crate::object::look;
use crate::path::encode_value;
use crate::request::{Body, Guard, Refusal, Repeat, Request, call, guarded};
use crate::types::{Failure, FailureKind, Host};
use crate::write::taken;
use crate::xml::escaped;

/// The most parts of one upload.
pub(crate) const MAX_PARTS: u64 = 10_000;
/// The largest body of the host's `http`, which carries the list of parts.
const MAX_LIST_BYTES: u64 = 1024 * 1024;
/// What one part takes in that list beside its `ETag`.
const PART_BYTES: u64 = 64;
/// How many uploads whose abort failed are remembered.
const MAX_LEFTOVERS: usize = 16;

/// An upload that is begun.
#[derive(Clone, Debug)]
pub(crate) struct Upload {
    /// The object's address.
    url: String,
    id: String,
}

impl Upload {
    pub(crate) fn part_url(&self, number: u64) -> String {
        format!("{}?partNumber={number}&{}", self.url, self.query())
    }

    fn query(&self) -> String {
        format!("uploadId={}", encode_value(&self.id))
    }

    fn own_url(&self) -> String {
        format!("{}?{}", self.url, self.query())
    }
}

/// Uploads `parts` parts to the object at `url` (`path` in the tree); `send`
/// sends the part of the given number, from 1, and answers its `ETag`.
pub(crate) fn run(
    s3: &mut S3,
    host: &mut dyn Host,
    (url, path): (&str, &str),
    (guard, parts): (Guard, u64),
    send: impl FnMut(&mut dyn Host, &Upload, u64) -> Result<String, Failure>,
) -> Result<(), Failure> {
    // Not repeated after a lost answer: that would leave an upload nobody knows the id of.
    let begun = call(
        host,
        &Request {
            repeat: Repeat::Undone,
            ..Request::new("POST", &format!("{url}?uploads="))
        },
    )?;
    let upload = Upload {
        url: url.to_owned(),
        id: answers::upload_id(&begun.body)?,
    };
    let done = fill(host, &upload, parts, send)
        .and_then(|list| complete(host, &upload, path, guard, &list));
    if done.is_err() {
        s3.abandon(host, upload);
    }
    done
}

/// Sends the parts one after another and answers the list that completes the upload.
fn fill(
    host: &mut dyn Host,
    upload: &Upload,
    parts: u64,
    mut send: impl FnMut(&mut dyn Host, &Upload, u64) -> Result<String, Failure>,
) -> Result<String, Failure> {
    let mut list = String::from("<CompleteMultipartUpload>");
    for number in 1..=parts {
        let etag = escaped(&send(host, upload, number)?);
        // Better now than after the last part.
        if (etag.len() as u64 + PART_BYTES) * parts > MAX_LIST_BYTES {
            return Err(Failure::coded(FailureKind::NotSupported, codes::TOO_LARGE));
        }
        list.push_str(&format!(
            "<Part><PartNumber>{number}</PartNumber><ETag>{etag}</ETag></Part>"
        ));
    }
    list.push_str("</CompleteMultipartUpload>");
    Ok(list)
}

/// `CompleteMultipartUpload`. It may run twice, and a server that has already done it then says that
/// there is no such upload or that the target is taken: so after a lost answer these two mean that
/// nobody knows.
fn complete(
    host: &mut dyn Host,
    upload: &Upload,
    path: &str,
    guard: Guard,
    list: &str,
) -> Result<(), Failure> {
    let url = upload.own_url();
    let mut again = false;
    let answer = guarded(guard, |mut headers, _| {
        // The upload took its time since the first look.
        if again {
            look(host, path)?;
        }
        again = guard != Guard::Replace;
        headers.push(("Content-Type".to_owned(), "application/xml".to_owned()));
        let request = Request {
            headers,
            body: Body::Bytes(list.as_bytes()),
            ..Request::new("POST", &url)
        };
        call(host, &request)
    });
    let unconfirmed = || Failure::coded(FailureKind::Io, codes::UNCONFIRMED);
    match answer {
        Ok(answer) => answers::completed(&answer.body).map_err(|_| unconfirmed()),
        Err(refusal) if refusal.unsure && lost(&refusal) => Err(unconfirmed()),
        Err(refusal) => Err(taken(refusal)),
    }
}

fn lost(refusal: &Refusal) -> bool {
    refusal.unmet() || refusal.code == "NoSuchUpload"
}

impl S3 {
    /// Ends `upload` without a file; also when the person stopped the job. One that cannot be
    /// ended now is tried once more with the next call.
    fn abandon(&mut self, host: &mut dyn Host, upload: Upload) {
        if !abort(host, &upload) && self.leftovers.len() < MAX_LEFTOVERS {
            self.leftovers.push(upload);
        }
    }

    /// The second try for what [`Self::abandon`] could not end.
    pub(crate) fn sweep(&mut self, host: &mut dyn Host) {
        for upload in std::mem::take(&mut self.leftovers) {
            if !abort(host, &upload) {
                host.log(
                    "warn",
                    "an unfinished upload could not be removed; its parts stay in the bucket",
                );
            }
        }
    }
}

/// `AbortMultipartUpload`; an upload that is not there any more is as good.
fn abort(host: &mut dyn Host, upload: &Upload) -> bool {
    let url = upload.own_url();
    let request = Request {
        unstoppable: true,
        ..Request::new("DELETE", &url)
    };
    match call(host, &request) {
        Ok(_) => true,
        Err(refusal) => refusal.status == 404,
    }
}

#[cfg(test)]
#[path = "multipart_tests.rs"]
mod tests;
