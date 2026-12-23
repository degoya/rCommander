//! An in-process SSH server for the session tests: no Docker, no network beyond 127.0.0.1.
//!
//! It accepts a password (also as the answer to a `keyboard-interactive` prompt, with a one-time
//! code after it when [`ServerOptions::second_factor`] is set), the public keys it is given and,
//! with [`ServerOptions::user_ca`], the user certificates that CA signed for the user,
//! offers the methods it is told to, acts out a few `exec` commands ([`super::exec`]; any other
//! is echoed back), and echoes what a shell channel receives. Every
//! TCP connection it accepts is counted, so a test can prove that two channels share one, and
//! so is every authentication request it receives ([`TestServer::auth_attempts`]: no secret
//! before a trusted host key);
//! [`TestServer::freeze`] makes the connections accepted so far go silent, which to the client
//! looks like a dead network. Every forwarding request a client sends is recorded
//! ([`TestServer::forward_requests`]); with `probe_forwarding` the server tries to open agent,
//! X11, forwarded TCP/IP and session channels towards the client after the login and records
//! whether the client took them ([`TestServer::probes`]). With [`ServerOptions::sftp`] it serves
//! the `sftp` subsystem from a directory on disk (`super::sftp`); with
//! [`ServerOptions::direct_tcpip`] it carries `direct-tcpip` channels to ports of 127.0.0.1
//! (`direct_tcpip.rs`, RC-110-03): a jump host, or the server end of a port forward.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use russh::{
    Channel, ChannelId, MethodKind, MethodSet, Sig,
    keys::{Certificate, PublicKey},
    server::{
        self, Auth, ChannelOpenHandle, Msg, PublicKeyOffer, Response, Session, VerifiedPublicKey,
    },
};
use tokio::{net::TcpListener, task::JoinHandle};

use self::link::Link;
use super::exec::ExecRuns;

pub use self::direct_tcpip::echo_server;
pub use self::kbd::SecondFactor;
pub use self::link::silent_server;
pub use self::options::ServerOptions;

mod ca;
mod direct_tcpip;
mod kbd;
pub(super) mod link;
mod options;

/// A running server; stopped when dropped.
pub struct TestServer {
    pub port: u16,
    accepts: Arc<AtomicUsize>,
    auth_attempts: Arc<AtomicUsize>,
    seen: Arc<Seen>,
    links: Arc<Mutex<Vec<Arc<AtomicBool>>>>,
    exec: Arc<ExecRuns>,
    task: JoinHandle<()>,
}

impl TestServer {
    /// Starts a server on a free port of 127.0.0.1.
    ///
    /// # Panics
    ///
    /// No port can be bound.
    pub async fn start(options: ServerOptions) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bind");
        let port = listener.local_addr().expect("address").port();
        let accepts = Arc::new(AtomicUsize::new(0));
        let auth_attempts = Arc::new(AtomicUsize::new(0));
        let seen = Arc::new(Seen::default());
        let links: Arc<Mutex<Vec<Arc<AtomicBool>>>> = Arc::default();
        let exec: Arc<ExecRuns> = Arc::default();
        let mut config = server::Config::default();
        config.keys = vec![options.host_key.clone()];
        config.methods = MethodSet::from(options.methods.as_slice());
        config.preferred = options.preferred();
        config.auth_rejection_time = Duration::ZERO;
        config.auth_rejection_time_initial = Some(Duration::ZERO);
        // russh's session waits while a channel's queue is full, and a forward test's echo
        // fills it: with small socket buffers (macOS) the session then stalls (RC-110-03).
        config.channel_buffer_size = 1 << 14;
        let config = Arc::new(config);
        let options = Arc::new(options);
        let task = {
            let (accepts, links) = (Arc::clone(&accepts), Arc::clone(&links));
            let attempts = Arc::clone(&auth_attempts);
            let recorded = Arc::clone(&seen);
            let runs = Arc::clone(&exec);
            tokio::spawn(async move {
                while let Ok((stream, _)) = listener.accept().await {
                    accepts.fetch_add(1, Ordering::SeqCst);
                    let frozen = Arc::new(AtomicBool::new(false));
                    lock(&links).push(Arc::clone(&frozen));
                    let link = Link { stream, frozen };
                    let handler = Handler {
                        options: Arc::clone(&options),
                        attempts: Arc::clone(&attempts),
                        seen: Arc::clone(&recorded),
                        channels: HashMap::new(),
                        sftp: HashSet::new(),
                        exec: Arc::clone(&runs),
                        kbd: kbd::Stage::default(),
                    };
                    let config = Arc::clone(&config);
                    tokio::spawn(async move {
                        if let Ok(running) = server::run_stream(config, link, handler).await {
                            let _ = running.await;
                        }
                    });
                }
            })
        };
        Self {
            port,
            accepts,
            auth_attempts,
            seen,
            links,
            exec,
            task,
        }
    }

    /// What the exec channels did: runs stopped by a close, signals received.
    #[must_use]
    pub fn exec_runs(&self) -> &ExecRuns {
        &self.exec
    }

    /// The TCP connections accepted so far.
    #[must_use]
    pub fn accepts(&self) -> usize {
        self.accepts.load(Ordering::SeqCst)
    }

    /// The authentication requests received so far (password, public key, keyboard-interactive
    /// prompt and answer): what a client sent before it was let in.
    #[must_use]
    pub fn auth_attempts(&self) -> usize {
        self.auth_attempts.load(Ordering::SeqCst)
    }

    /// The forwarding requests clients sent: `agent`, `x11`, `tcpip_forward`,
    /// `streamlocal_forward`.
    #[must_use]
    pub fn forward_requests(&self) -> Vec<&'static str> {
        lock(&self.seen.requests).clone()
    }

    /// The channels the server tried to open towards a client, each with whether it was
    /// accepted.
    #[must_use]
    pub fn probes(&self) -> Vec<(&'static str, bool)> {
        lock(&self.seen.probes).clone()
    }

    /// The `direct-tcpip` channels opened so far, over every connection.
    #[must_use]
    pub fn direct_opens(&self) -> usize {
        self.seen.direct.load(Ordering::SeqCst)
    }

    /// Every connection accepted so far stops answering and swallows what it is sent.
    pub fn freeze(&self) {
        for link in lock(&self.links).iter() {
            link.store(true, Ordering::SeqCst);
        }
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// What clients asked for and what they took.
#[derive(Default)]
struct Seen {
    requests: Mutex<Vec<&'static str>>,
    probes: Mutex<Vec<(&'static str, bool)>>,
    direct: AtomicUsize,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One connection's callbacks.
struct Handler {
    options: Arc<ServerOptions>,
    attempts: Arc<AtomicUsize>,
    seen: Arc<Seen>,
    /// Session channels no request has claimed yet; a subsystem takes its own.
    channels: HashMap<ChannelId, Channel<Msg>>,
    /// The channels SFTP or a `direct-tcpip` copy runs on: their data is theirs, not echoed.
    sftp: HashSet<ChannelId>,
    exec: Arc<ExecRuns>,
    /// Where its `keyboard-interactive` login stands.
    kbd: kbd::Stage,
}

impl Handler {
    fn requested(&self, what: &'static str) -> Result<bool, russh::Error> {
        lock(&self.seen.requests).push(what);
        Ok(false)
    }

    fn attempt(&self) {
        self.attempts.fetch_add(1, Ordering::SeqCst);
    }

    fn authorized(&self, key: &PublicKey) -> Auth {
        self.attempt();
        if self
            .options
            .authorized
            .iter()
            .any(|known| known.key_data() == key.key_data())
        {
            Auth::Accept
        } else {
            Auth::reject()
        }
    }
}

impl server::Handler for Handler {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        self.attempt();
        // russh hands a password over whatever the server offers: one that does not offer the
        // method refuses it, as a real server does.
        let offered = self.options.methods.contains(&MethodKind::Password);
        Ok(
            if offered
                && self.options.password.as_deref() == Some(password)
                && self.options.takes(user)
            {
                Auth::Accept
            } else {
                Auth::reject()
            },
        )
    }

    async fn auth_publickey_offered(
        &mut self,
        _user: &str,
        offer: PublicKeyOffer<'_>,
    ) -> Result<Auth, Self::Error> {
        // russh offers a certificate's key here too; with a CA, its signature decides.
        let authorized = self.authorized(offer.public_key);
        Ok(if self.options.user_ca.is_some() {
            Auth::Accept
        } else {
            authorized
        })
    }

    async fn auth_publickey(
        &mut self,
        _user: &str,
        key: VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        Ok(self.authorized(key.public_key))
    }

    async fn auth_openssh_certificate(
        &mut self,
        user: &str,
        certificate: &Certificate,
    ) -> Result<Auth, Self::Error> {
        self.attempt();
        Ok(ca::accepts(
            self.options.user_ca.as_ref(),
            user,
            certificate,
        ))
    }

    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        user: &str,
        _submethods: &str,
        response: Option<Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        self.attempt();
        if !self.options.takes(user) {
            return Ok(Auth::reject());
        }
        Ok(kbd::respond(&self.options, &mut self.kbd, response))
    }

    async fn auth_succeeded(&mut self, session: &mut Session) -> Result<(), Self::Error> {
        if self.options.probe_forwarding {
            let handle = session.handle();
            let seen = Arc::clone(&self.seen);
            tokio::spawn(async move {
                let agent = handle.channel_open_agent().await.is_ok();
                let x11 = handle.channel_open_x11("127.0.0.1", 6010).await.is_ok();
                let tcpip = handle
                    .channel_open_forwarded_tcpip("127.0.0.1", 8080, "127.0.0.1", 40_000)
                    .await
                    .is_ok();
                let shell = handle.channel_open_session().await.is_ok();
                lock(&seen.probes).extend([
                    ("agent", agent),
                    ("x11", x11),
                    ("forwarded_tcpip", tcpip),
                    ("session", shell),
                ]);
            });
        }
        Ok(())
    }

    async fn agent_request(
        &mut self,
        _channel: ChannelId,
        _session: &mut Session,
    ) -> Result<bool, Self::Error> {
        self.requested("agent")
    }

    async fn x11_request(
        &mut self,
        _channel: ChannelId,
        _single_connection: bool,
        _protocol: &str,
        _cookie: &str,
        _screen: u32,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.requested("x11").map(|_| ())
    }

    async fn tcpip_forward(
        &mut self,
        _address: &str,
        _port: &mut u32,
        _session: &mut Session,
    ) -> Result<bool, Self::Error> {
        self.requested("tcpip_forward")
    }

    async fn streamlocal_forward(
        &mut self,
        _socket_path: &str,
        _session: &mut Session,
    ) -> Result<bool, Self::Error> {
        self.requested("streamlocal_forward")
    }

    async fn channel_open_direct_tcpip(
        &mut self,
        channel: Channel<Msg>,
        host_to_connect: &str,
        port_to_connect: u32,
        _originator_address: &str,
        _originator_port: u32,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        // Its data goes to the TCP connection only; the echo of `data` would mix into it.
        self.sftp.insert(channel.id());
        let opens = &self.seen.direct;
        direct_tcpip::open(
            &self.options,
            opens,
            channel,
            host_to_connect,
            port_to_connect,
            reply,
        )
        .await;
        Ok(())
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        // Kept for a subsystem; any other request drops it, and the callbacks below see the rest.
        self.channels.insert(channel.id(), channel);
        reply.accept().await;
        Ok(())
    }

    async fn exec_request(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let opened = self.channels.remove(&channel);
        if let (Some(serve), Some(opened)) = (&self.options.sftp, opened)
            && let Some(sudo) = serve.sudo.clone()
            && super::sudo::asks_for_sudo(data)
        {
            self.sftp.insert(channel);
            session.channel_success(channel)?;
            super::sudo::run(opened, data, serve, sudo);
            return Ok(());
        }
        self.exec.start(channel, data, session)
    }

    async fn channel_eof(
        &mut self,
        channel: ChannelId,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.exec.eof(channel, session)
    }

    async fn channel_close(
        &mut self,
        channel: ChannelId,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.exec.closed(channel);
        Ok(())
    }

    async fn signal(
        &mut self,
        _channel: ChannelId,
        signal: Sig,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.exec.signal(&signal);
        Ok(())
    }

    async fn pty_request(
        &mut self,
        channel: ChannelId,
        _term: &str,
        _cols: u32,
        _rows: u32,
        _pix_width: u32,
        _pix_height: u32,
        _modes: &[(russh::Pty, u32)],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.channels.remove(&channel);
        if self.options.silent_pty {
            return Ok(());
        }
        session.channel_success(channel)
    }

    async fn shell_request(
        &mut self,
        channel: ChannelId,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.channels.remove(&channel);
        session.channel_success(channel)
    }

    async fn subsystem_request(
        &mut self,
        channel: ChannelId,
        name: &str,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        match (name, &self.options.sftp, self.channels.remove(&channel)) {
            ("sftp", Some(serve), Some(opened)) => {
                self.sftp.insert(channel);
                session.channel_success(channel)?;
                super::sftp::serve(opened, serve.clone());
                Ok(())
            }
            _ => session.channel_failure(channel),
        }
    }

    async fn data(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        if self.sftp.contains(&channel) || self.exec.swallows(channel) {
            return Ok(());
        }
        session.data(channel, data.to_vec())
    }
}
