//! The time a login may take, without the time its secrets take (RC-130-34).
//!
//! The limit on the authentication is there for a server that stops answering. A secret comes
//! from this side: a secret source may ask a person first, who takes as long as they need. While
//! a secret is waited for, the clock stands still; a source has its own limits, and the setup as
//! a whole can be cancelled at any time.

use std::{future::poll_fn, pin::pin, sync::Mutex, task::Poll, time::Duration};

use async_trait::async_trait;
use secrecy::SecretString;
use tokio::time::{Instant, sleep_until};

use super::{CredentialError, Credentials, KeyMaterial};
use crate::recover::LockOrRecover as _;

/// What is known of the waiting so far.
#[derive(Default)]
struct Waits {
    /// The waits that are over, together.
    over: Duration,
    /// When the one going on began.
    since: Option<Instant>,
}

/// The clock of one login.
#[derive(Default)]
pub(super) struct LoginClock {
    waits: Mutex<Waits>,
}

impl LoginClock {
    /// `work` within `limit`, not counting what it spends in [`LoginClock::uncounted`]; `None`
    /// when the limit ran out.
    pub async fn within<T>(&self, limit: Duration, work: impl Future<Output = T>) -> Option<T> {
        let started = Instant::now();
        let mut work = pin!(work);
        let mut timer = pin!(sleep_until(started + limit));
        poll_fn(|context| {
            if let Poll::Ready(done) = work.as_mut().poll(context) {
                return Poll::Ready(Some(done));
            }
            // Only `work` changes the waits, in the poll above.
            let over = {
                let waits = self.waits.lock_or_recover("ssh.login_clock");
                if waits.since.is_some() {
                    // The secret wakes this task when it is there.
                    return Poll::Pending;
                }
                waits.over
            };
            let deadline = started + limit + over;
            if timer.deadline() != deadline {
                timer.as_mut().reset(deadline);
            }
            timer.as_mut().poll(context).map(|()| None)
        })
        .await
    }

    /// `wait` with the clock standing still; one at a time, inside [`LoginClock::within`].
    async fn uncounted<T>(&self, wait: impl Future<Output = T>) -> T {
        self.waits.lock_or_recover("ssh.login_clock").since = Some(Instant::now());
        let done = wait.await;
        let mut waits = self.waits.lock_or_recover("ssh.login_clock");
        if let Some(since) = waits.since.take() {
            waits.over += since.elapsed();
        }
        done
    }
}

/// `credentials`, each of whose answers `clock` does not count.
pub(super) struct Uncounted<'a> {
    pub credentials: &'a dyn Credentials,
    pub clock: &'a LoginClock,
}

#[async_trait]
impl Credentials for Uncounted<'_> {
    async fn password(&self) -> Result<Option<SecretString>, CredentialError> {
        self.clock.uncounted(self.credentials.password()).await
    }

    async fn private_key(&self) -> Result<Option<KeyMaterial>, CredentialError> {
        self.clock.uncounted(self.credentials.private_key()).await
    }

    async fn totp_code(&self) -> Result<Option<SecretString>, CredentialError> {
        self.clock.uncounted(self.credentials.totp_code()).await
    }
}

#[cfg(test)]
#[path = "login_clock_tests.rs"]
mod tests;
