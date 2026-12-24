//! `http-streams` (contract 0.9.0, RC-130-09): a body out of a source and an answer into a sink,
//! past the window `http.request` is held to.
//!
//! A part is held in memory as a whole, since its hash is in the signature that goes before it: at
//! most [`MAX_PART_BYTES`], at most [`OWN_PART_BUFFERS`] of them for one connection and at most
//! [`MAX_PART_BUFFERS`] in the whole program, whatever number of plugins and jobs run. Beside them
//! a source that is a stream keeps the part named last ([`SourceReader::hold_from`]). An answer is never held: every piece goes into the sink as it
//! arrives.
//!
//! What was moved earns its time ([`MIN_BYTES_PER_SECOND`]); only the rest is charged to the
//! call's HTTP budget (RC-080-69), so a long file is no slow plugin, and a server that keeps many
//! small requests waiting still ends the call.

use std::{
    future::Future,
    sync::Arc,
    time::{Duration, Instant},
};

use rc_plugin_types::{Failure, FailureKind};
use sha2::{Digest as _, Sha256};
use tokio::sync::Semaphore;

use super::{HttpGrant, http, request};
use crate::{
    bindings::rcommander::plugin::types,
    compile_cache::{hex, sha256_hex},
    failure::{self, codes},
    runtime::PluginStoreState,
    streams::{MAX_WINDOW_BYTES, SourceReader, read_window},
};

/// The most bytes one `send` carries: one part.
pub const MAX_PART_BYTES: u64 = 64 * 1024 * 1024;
/// How many parts are held in memory at once, in the whole program: 256 MiB of bodies. Every upload
/// that streams keeps one part more in its source, at most [`MAX_PART_BYTES`] and a few MiB, and a
/// connection has at most `limits.max_concurrent` uploads.
const MAX_PART_BUFFERS: usize = 4;
pub(super) static PART_BUFFERS: Semaphore = Semaphore::const_new(MAX_PART_BUFFERS);
/// How many of them one connection has at most, so that its slow uploads leave some to the others.
pub(super) const OWN_PART_BUFFERS: usize = 2;
/// The slowest transfer that is still one: what bounds the time of a part.
const MIN_BYTES_PER_SECOND: u64 = 64 * 1024;
/// The longest one transfer may take, whatever its length.
const MAX_TRANSFER_SECONDS: u64 = 30 * 24 * 60 * 60;
/// How soon a waiting request notices that the person stopped the call.
const CANCEL_POLL: Duration = Duration::from_millis(50);

/// The time `bytes` earn at the slowest pace.
fn earned(bytes: u64) -> Duration {
    Duration::from_secs((bytes / MIN_BYTES_PER_SECOND).min(MAX_TRANSFER_SECONDS))
}

/// The part of `source` a `send` names, with its SHA-256. A source shorter than that changed under
/// the plugin: refused, not sent shorter.
async fn read_part(
    source: &Arc<dyn SourceReader>,
    offset: u64,
    length: u64,
) -> Result<(Vec<u8>, String), Failure> {
    let wanted = usize::try_from(length).map_err(|_| request::too_large())?;
    let short = || failure::coded(FailureKind::Io, codes::PLUGIN_SOURCE_FAILED);
    let end = offset.checked_add(length).ok_or_else(short)?;
    let mut part = Vec::with_capacity(wanted);
    let mut hash = Sha256::new();
    while part.len() < wanted {
        let at = offset + part.len() as u64;
        let window = u32::try_from(end - at)
            .unwrap_or(MAX_WINDOW_BYTES)
            .min(MAX_WINDOW_BYTES);
        let read = read_window(Arc::clone(source), at, window).await?;
        if read.is_empty() || read.len() > window as usize {
            return Err(short());
        }
        hash.update(&read);
        part.extend_from_slice(&read);
    }
    Ok((part, hex(&hash.finalize())))
}

impl PluginStoreState {
    /// `http-streams.send`: one request whose body is `length` bytes of the source `body` from
    /// `offset`.
    pub(crate) async fn http_send(
        &mut self,
        method: String,
        url: String,
        headers: Vec<(String, String)>,
        body: u32,
        offset: u64,
        length: u64,
    ) -> Result<http::HttpResponse, types::Failure> {
        let sent = async {
            let grant = self.transfer_grant()?;
            if length > MAX_PART_BYTES {
                return Err(request::too_large());
            }
            // The call goes on without it: the plugin can still take back what it began.
            let patience = grant.timeout.min(self.sending_time_left());
            if patience.is_zero() {
                return Err(over_budget());
            }
            let source = self.streams.source(body)?;
            let target = grant.target(&url)?;
            let checked = grant.checked(target, &method, &url, &headers)?;
            // Only for a request that goes out: what is held costs memory.
            if length > 0 {
                source.hold_from(offset);
            }
            // Waiting for a buffer and for the source is the host's time, not the plugin's.
            let started = Instant::now();
            let part = self
                .unless_cancelled(async {
                    // The connection's own first: who waits for it keeps none from the others.
                    let own = grant.own_parts.acquire().await;
                    let own = own.map_err(failure::host_failed)?;
                    let shared = grant.part_buffers.acquire().await;
                    let buffer = (own, shared.map_err(failure::host_failed)?);
                    let (part, hash) = read_part(&source, offset, length).await?;
                    Ok((buffer, part, hash))
                })
                .await;
            self.credit_host_time(started.elapsed());
            // Held until the answer is read: the client keeps the part as long as that.
            let (_buffer, part, hash) = part?;
            let limit = patience + earned(length);
            let started = Instant::now();
            let answer = self
                .unless_cancelled(async {
                    let reply = grant.dispatch(checked, part, Some(&hash), limit).await?;
                    grant.answer(reply).await
                })
                .await;
            self.credit_transfer(started.elapsed(), length, &grant)?;
            if answer.is_ok() {
                self.moved_bytes();
            }
            answer
        };
        let sent = sent.await;
        sent.map_err(|failure| self.handed(failure))
    }

    /// `http-streams.receive`: a GET whose 2xx body goes into the sink `out` from its start, at
    /// most `length` bytes; any other status is answered as `http.request` answers it.
    pub(crate) async fn http_receive(
        &mut self,
        url: String,
        headers: Vec<(String, String)>,
        out: u32,
        length: u64,
    ) -> Result<http::HttpResponse, types::Failure> {
        let received = async {
            let grant = self.transfer_grant()?;
            let started = Instant::now();
            let mut moved = 0;
            let answer = self
                .receive_into(&grant, &url, &headers, out, length, &mut moved)
                .await;
            self.credit_transfer(started.elapsed(), moved, &grant)?;
            answer
        };
        let received = received.await;
        received.map_err(|failure| self.handed(failure))
    }

    async fn receive_into(
        &mut self,
        grant: &HttpGrant,
        url: &str,
        headers: &[(String, String)],
        out: u32,
        length: u64,
        moved: &mut u64,
    ) -> Result<http::HttpResponse, Failure> {
        let target = grant.target(url)?;
        let checked = grant.checked(target, "GET", url, headers)?;
        let empty = sha256_hex(b"");
        let limit = grant.timeout + earned(length);
        let mut reply = self
            .unless_cancelled(in_time(
                grant.timeout,
                grant.dispatch(checked, Vec::new(), Some(&empty), limit),
            ))
            .await?;
        if !reply.response.status().is_success() {
            return self
                .unless_cancelled(in_time(grant.timeout, grant.answer(reply)))
                .await;
        }
        let wanted = stated_length(&reply.response);
        // More than was asked for is another answer than the one asked for - a server that
        // ignored the range, say - and never cut to fit.
        if wanted.is_some_and(|wanted| wanted > length) {
            return Err(request::answer_too_large());
        }
        loop {
            let next = async {
                reply
                    .response
                    .chunk()
                    .await
                    .map_err(|_| request::request_failed())
            };
            let Some(chunk) = self.unless_cancelled(in_time(grant.timeout, next)).await? else {
                break;
            };
            if chunk.len() as u64 > length - *moved {
                return Err(request::answer_too_large());
            }
            for window in chunk.chunks(MAX_WINDOW_BYTES as usize) {
                self.streams.write_at(out, *moved, window).await?;
                *moved += window.len() as u64;
            }
            self.moved_bytes();
        }
        // A connection that closes ends a body whose length nobody stated; the range says it too.
        if wanted.is_some_and(|wanted| *moved < wanted) {
            return Err(request::request_failed());
        }
        let (status, headers) = grant.head(&reply, false);
        Ok(http::HttpResponse {
            status,
            headers,
            body: Vec::new(),
        })
    }

    /// The grant of the store, while the call has HTTP time left.
    fn transfer_grant(&mut self) -> Result<HttpGrant, Failure> {
        let grant = self
            .http
            .clone()
            .ok_or_else(|| failure::coded(FailureKind::AccessDenied, codes::PLUGIN_HTTP_DENIED))?;
        if self.http_time_left() {
            Ok(grant)
        } else {
            Err(over_budget())
        }
    }

    /// Gives the time of a transfer back to the call: what `bytes` earned in full, the rest within
    /// the call's HTTP budget.
    fn credit_transfer(
        &mut self,
        elapsed: Duration,
        bytes: u64,
        grant: &HttpGrant,
    ) -> Result<(), Failure> {
        let moving = elapsed.min(earned(bytes));
        self.credit_host_time(moving);
        if self.credit_http_time(elapsed - moving, grant.timeout) {
            Ok(())
        } else {
            Err(over_budget())
        }
    }

    /// `work`, dropped with everything it holds once the person stops the call. Only transfers and
    /// the reading `http.request`s under way end this way: one sent afterwards still goes out, so a
    /// plugin can take back what it began at the server.
    pub(super) async fn unless_cancelled<T>(
        &mut self,
        work: impl Future<Output = Result<T, Failure>> + Send,
    ) -> Result<T, Failure> {
        let mut work = std::pin::pin!(work);
        loop {
            if self.cancelled() {
                return Err(failure::coded(
                    FailureKind::Cancelled,
                    codes::PLUGIN_CANCELLED,
                ));
            }
            tokio::select! {
                biased;
                done = &mut work => return done,
                () = tokio::time::sleep(CANCEL_POLL) => {}
            }
        }
    }
}

/// How long the body of `answer` is by its `Content-Length`, else by its `Content-Range`.
fn stated_length(answer: &reqwest::Response) -> Option<u64> {
    answer.content_length().or_else(|| {
        let range = answer.headers().get(reqwest::header::CONTENT_RANGE)?;
        let range = range.to_str().ok()?.trim().strip_prefix("bytes ")?;
        let (first, last) = range.split_once('/')?.0.split_once('-')?;
        let (first, last): (u64, u64) = (first.parse().ok()?, last.parse().ok()?);
        last.checked_sub(first)?.checked_add(1)
    })
}

/// `work`, or `plugin_http_failed` when nothing came of it within `limit`.
async fn in_time<T>(
    limit: Duration,
    work: impl Future<Output = Result<T, Failure>> + Send,
) -> Result<T, Failure> {
    tokio::time::timeout(limit, work)
        .await
        .unwrap_or_else(|_| Err(request::request_failed()))
}

fn over_budget() -> Failure {
    failure::coded(FailureKind::Other, codes::PLUGIN_HTTP_TIME_BUDGET)
}

#[cfg(test)]
#[path = "streams_tests.rs"]
mod tests;
