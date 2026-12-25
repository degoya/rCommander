//! What the test server accepts and offers ([`ServerOptions`]).

use std::path::PathBuf;

use russh::{
    MethodKind, Preferred, kex,
    keys::{PrivateKey, PublicKey},
};

use super::super as testkit;
use super::SecondFactor;

/// What the server accepts and offers.
#[derive(Clone)]
pub struct ServerOptions {
    pub host_key: PrivateKey,
    /// The password accepted for every user; none when `None`.
    pub password: Option<String>,
    /// The one user a password is accepted for, asked either way; every user when `None`.
    pub user: Option<String>,
    /// The public keys accepted for every user.
    pub authorized: Vec<PublicKey>,
    /// An `authorized_keys` file whose keys are accepted too, read at every login (RC-130-82).
    pub authorized_keys: Option<PathBuf>,
    /// The methods offered to the client.
    pub methods: Vec<MethodKind>,
    /// After the login, try to open channels towards the client ([`super::TestServer::probes`]).
    pub probe_forwarding: bool,
    /// The `sftp` subsystem; refused when `None`.
    pub sftp: Option<testkit::SftpServe>,
    /// A one-time code `keyboard-interactive` asks for after the password (RC-060-08).
    pub second_factor: Option<SecondFactor>,
    /// Carry `direct-tcpip` channels to ports of 127.0.0.1 (RC-110-03); refused when false.
    pub direct_tcpip: bool,
    /// The CA whose user certificates are accepted, as `TrustedUserCAKeys` does (RC-060-09):
    /// signed by it, valid now and naming the user among its principals.
    pub user_ca: Option<PublicKey>,
    /// Leave every `pty-req` unanswered while the session lives on, as a server that hangs.
    pub silent_pty: bool,
    /// Offer no `mlkem768x25519-sha256`, as OpenSSH before 9.9 (RC-120-57).
    pub without_mlkem: bool,
}

impl ServerOptions {
    /// Whether a password is accepted for `user`.
    pub(super) fn takes(&self, user: &str) -> bool {
        self.user.as_deref().is_none_or(|only| only == user)
    }

    /// Whether `key` is accepted: one of the fixed keys, or one the served file holds, read as
    /// lines of a plain key without options.
    pub(super) fn accepts(&self, key: &PublicKey) -> bool {
        let filed = self
            .authorized_keys
            .as_deref()
            .and_then(|file| std::fs::read_to_string(file).ok())
            .unwrap_or_default();
        self.authorized
            .iter()
            .any(|known| known.key_data() == key.key_data())
            || filed
                .lines()
                .filter_map(|line| PublicKey::from_openssh(line).ok())
                .any(|known| known.key_data() == key.key_data())
    }

    /// A server with `host_key` that takes [`testkit::PASSWORD`] and the fixtures' client keys over
    /// `password`, `publickey` and `keyboard-interactive`.
    #[must_use]
    pub fn new(host_key: PrivateKey) -> Self {
        Self {
            host_key,
            password: Some(testkit::PASSWORD.to_owned()),
            user: None,
            authorized: testkit::client_public_keys(),
            authorized_keys: None,
            methods: vec![
                MethodKind::Password,
                MethodKind::PublicKey,
                MethodKind::KeyboardInteractive,
            ],
            probe_forwarding: false,
            sftp: None,
            second_factor: None,
            direct_tcpip: false,
            user_ca: None,
            silent_pty: false,
            without_mlkem: false,
        }
    }

    /// The algorithms offered in the key exchange.
    pub(super) fn preferred(&self) -> Preferred {
        let mut preferred = Preferred::DEFAULT;
        if self.without_mlkem {
            preferred
                .kex
                .to_mut()
                .retain(|name| *name != kex::MLKEM768X25519_SHA256);
        }
        preferred
    }
}
