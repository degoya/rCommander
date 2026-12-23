//! One open session of the pool and the leases of the channels on it. A session whose connection
//! leads elsewhere now is retired (RC-130-23): out of the pool, it serves the channels it has and
//! closes with the last one.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use rc_remote::SshSession;
use tokio_util::sync::CancellationToken;

use super::{Route, SessionStatus, SshState, Way, lock};
use crate::{ConnectionId, secret_sources::LeaseClaim};

/// One channel's share of a session.
pub struct ChannelLease {
    live: Arc<Live>,
    /// Set by [`ChannelLease::end_unused`]: when the channel was last used.
    unused_since: Option<Instant>,
}

impl ChannelLease {
    pub(crate) fn new(live: Arc<Live>) -> Self {
        live.channels.fetch_add(1, Ordering::SeqCst);
        Self {
            live,
            unused_since: None,
        }
    }

    /// The pool's entry the channel runs on.
    pub(crate) fn live(&self) -> &Arc<Live> {
        &self.live
    }

    /// The session the channel runs on.
    pub(crate) fn session(&self) -> &SshSession {
        &self.live.session
    }

    /// How long the session may go without a channel before it closes; `None`: never.
    pub(crate) fn idle_close(&self) -> Option<Duration> {
        self.live.idle_close
    }

    /// Ends the lease of a channel nobody used since `since` (an idle SFTP backend, RC-080-51):
    /// the session counts as idle from then, or from the end of its last other channel when that
    /// came later, so it closes after its idle time and not that long once more.
    pub(crate) fn end_unused(mut self, since: Instant) {
        self.unused_since = Some(since);
        drop(self);
    }
}

impl Drop for ChannelLease {
    fn drop(&mut self) {
        let ended = match self.unused_since {
            Some(since) => since.max(*lock(&self.live.last_end)),
            None => {
                let now = Instant::now();
                *lock(&self.live.last_end) = now;
                now
            }
        };
        if self.live.channels.fetch_sub(1, Ordering::SeqCst) == 1 {
            *lock(&self.live.idle_since) = ended;
            self.live.end_when_spent();
        }
    }
}

/// An open session in the pool.
pub(crate) struct Live {
    pub session: SshSession,
    channels: AtomicUsize,
    idle_since: Mutex<Instant>,
    /// When the last lease that was in use ended, or the session came up.
    last_end: Mutex<Instant>,
    /// `None`: never closed for being idle.
    pub idle_close: Option<Duration>,
    /// Set when the session is closed on purpose, so its end is not reported as lost.
    pub closing: AtomicBool,
    /// The jump hosts it runs through, by connection name (RC-110-03).
    hops: Vec<String>,
    /// What secret sources lent for it, its jump hosts' included (RC-130-11).
    pub leases: Arc<LeaseClaim>,
    /// Where it was built to; `None` for a quick connection, which nothing changes.
    route: Option<Route>,
    /// Out of the pool: it takes no further channel ([`Live::retire`]).
    retired: AtomicBool,
    /// Cancelled once it is retired and without a channel.
    spent: CancellationToken,
}

impl Live {
    pub(crate) fn new(
        session: SshSession,
        idle_close_secs: u32,
        way: Way,
        leases: Arc<LeaseClaim>,
    ) -> Self {
        Self {
            session,
            channels: AtomicUsize::new(0),
            idle_since: Mutex::new(Instant::now()),
            last_end: Mutex::new(Instant::now()),
            idle_close: (idle_close_secs > 0)
                .then(|| Duration::from_secs(u64::from(idle_close_secs))),
            closing: AtomicBool::new(false),
            hops: way.hops,
            leases,
            route: way.route,
            retired: AtomicBool::new(false),
            spent: CancellationToken::new(),
        }
    }

    /// How long no channel has been open; `None` while one is.
    pub(crate) fn idle_for(&self) -> Option<Duration> {
        (self.channels.load(Ordering::SeqCst) == 0).then(|| lock(&self.idle_since).elapsed())
    }

    /// Where it was built to.
    pub(crate) fn route(&self) -> Option<&Route> {
        self.route.as_ref()
    }

    /// Whether the session left the pool because its connection leads elsewhere now.
    pub(crate) fn retired(&self) -> bool {
        self.retired.load(Ordering::SeqCst)
    }

    /// Takes the session out of use: the channels open on it stay, and it closes with the last
    /// one ([`Live::spent`]), at once when it has none.
    pub(crate) fn retire(&self) {
        self.retired.store(true, Ordering::SeqCst);
        self.end_when_spent();
    }

    /// After the flag as after the count: whichever changes last sees the other.
    fn end_when_spent(&self) {
        if self.retired() && self.channels.load(Ordering::SeqCst) == 0 {
            self.spent.cancel();
        }
    }

    /// Waits until the session is retired and its last channel ended.
    pub(crate) async fn spent(&self) {
        self.spent.cancelled().await;
    }

    pub(crate) fn status(&self, id: ConnectionId) -> SessionStatus {
        SessionStatus {
            connection_id: id,
            state: SshState::Connected,
            login: Some(self.session.auth().clone()),
            host_key_fingerprint: Some(self.session.host_key().fingerprint.clone()),
            channels: self.channels.load(Ordering::SeqCst),
            via: self.hops.clone(),
        }
    }
}
