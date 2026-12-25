//! `connections.key_setup` and `connections.key_setup_answer` (RC-130-82, both `GuiOnly`): an SSH
//! connection that signs in with a password gets a key.
//!
//! The first makes the key pair in memory - or takes the public half of the key the connection has
//! stored - looks at the server's `authorized_keys` and answers the question; nothing is changed.
//! A yes then does these steps, in this order:
//!
//! 1. the new private key goes into the vault, never over another one;
//! 2. the line is appended on the server ([`rc_remote::SftpVfs::append_key`]);
//! 3. a connection of its own signs in with the key alone;
//! 4. only when that worked, the connection's sign-in method becomes the key.
//!
//! The stored password stays, and after a stop between any two steps the connection signs in as
//! before: the method changes last. Done again, the stored key is used and its line is found.
//!
//! The server is reached as the connection's own user over its own session, never as root. A
//! connection that leads elsewhere than when the person was asked ends it before the next step.
//!
//! Refused are connections whose sign-in is not their own to change: a shared credential, an
//! agent, a key file, a certificate, a secret source.

use std::sync::Arc;

use jiff::{Timestamp, tz::TimeZone};
use rc_remote::{
    SftpVfs, private_key,
    sftp::{SftpCase, SftpLimits},
    ssh::{AuthKind, AuthUsed},
};
use rc_vault::SecretString;

use super::{connection_routes::StoredWay, secrets::open_key, sessions_chain::Login};
use crate::{
    AuthMethod, Connection, ConnectionId, ConnectionKind, ConnectionPatch, Engine, EngineError,
    EngineEvent, KeyLineState, KeySetupOutcome, KeySetupPlan, KeySetupReport, KeySetupStep,
    KeySignIn, Outcome, SecretKind, SessionError, StoredKey, TreeChange, TreeItem,
    secrets::field,
    sessions::{AskedKey, ChannelLease, Route},
};

fn not_possible() -> EngineError {
    EngineError::Session(SessionError::KeySetupNotPossible)
}

fn stale() -> EngineError {
    EngineError::Session(SessionError::KeySetupStale)
}

fn answer(outcome: KeySetupOutcome) -> Outcome {
    Outcome::KeySetup(Box::new(outcome))
}

impl Engine {
    /// `connections.key_setup`: the question about connection `id`.
    ///
    /// # Errors
    ///
    /// The connection's sign-in cannot be set up here (`key_setup_not_possible`), its session or
    /// SFTP does not open, or the server refuses a look.
    pub(crate) async fn key_setup(&self, id: ConnectionId) -> Result<Outcome, EngineError> {
        let connection = self.key_setup_target(id).await?;
        // The server and the hosts the person is shown are the ones `route` is made of.
        let StoredWay {
            target,
            hops,
            route,
        } = self.stored_way(id).await?;
        let comment = comment();
        let (new_key, public) = match connection.key.clone() {
            Some(stored) => (None, stored),
            None => {
                let key = private_key::generate(&comment)?;
                self.remember_secret(&key);
                let (public, _) = open_key(&key, None).await?;
                (Some(key), public)
            }
        };
        let line = format!("{} {comment}", public.public_key);
        let step: KeySetupStep = {
            let sftp = self.key_setup_sftp(id, &route).await?;
            sftp.look_for_key(&line).await?.into()
        };
        let mut plan = KeySetupPlan {
            question: 0,
            connection_id: id,
            name: target.name,
            user: target.username.unwrap_or_default(),
            host: target.host,
            port: target.port,
            hops: hops.into_iter().map(|hop| hop.name).collect(),
            line: line.clone(),
            new_key: new_key.is_some(),
            step,
        };
        plan.question = self.inner.sessions.key_setup.ask(AskedKey {
            connection: id,
            route,
            new_key,
            public,
            line,
            step,
        });
        Ok(answer(KeySetupOutcome::Asked(plan)))
    }

    /// `connections.key_setup_answer`: a no forgets the key, a yes sets it up.
    ///
    /// # Errors
    ///
    /// The vault is locked or absent (the question stays open), the question or the connection is
    /// not what it was (`key_setup_stale`), or the server was lost before the line was written.
    pub(crate) async fn key_setup_answer(
        &self,
        question: u64,
        accept: bool,
    ) -> Result<Outcome, EngineError> {
        let desk = &self.inner.sessions.key_setup;
        if !accept {
            drop(desk.take(question));
            return Ok(answer(KeySetupOutcome::Dropped));
        }
        // Before the question is taken: the window unlocks the vault and answers again.
        self.vault_handle().await?.touch()?;
        let asked = desk.take(question).ok_or_else(stale)?;
        let id = asked.connection;
        let connection = self.key_setup_target(id).await?;
        let same_key = match (&connection.key, &asked.new_key) {
            (None, Some(_)) => true,
            (Some(stored), None) => stored.public_key == asked.public.public_key,
            _ => false,
        };
        if !same_key {
            return Err(stale());
        }
        self.key_setup_route(id, &asked.route).await?;
        if let Some(key) = &asked.new_key {
            self.keep_new_key(id, key, &asked.public).await?;
        }
        let state = match asked.step {
            // The person entered it, or not: the sign-in tells.
            KeySetupStep::ByHand(stop) => KeyLineState::ByHand(stop),
            KeySetupStep::Append | KeySetupStep::Present => {
                let sftp = self.key_setup_sftp(id, &asked.route).await?;
                sftp.append_key(&asked.line).await?.into()
            }
        };
        let entered = match state {
            KeyLineState::Added | KeyLineState::Present | KeyLineState::Unknown => true,
            KeyLineState::ByHand(_) => matches!(asked.step, KeySetupStep::ByHand(_)),
            KeyLineState::Refused => false,
        };
        let sign_in = if entered {
            match self.adopt_key(id, &asked.route).await {
                Ok(()) => KeySignIn::Works,
                Err(error) => KeySignIn::Failed(error.code().to_owned()),
            }
        } else {
            KeySignIn::NotTried
        };
        tracing::info!(connection = %id, ?state, ?sign_in, "key sign-in set up");
        Ok(answer(KeySetupOutcome::Done(KeySetupReport {
            connection_id: id,
            name: connection.name,
            line: asked.line,
            state,
            sign_in,
        })))
    }

    /// The connection `id`, when its sign-in is its own and a password or a stored key.
    async fn key_setup_target(&self, id: ConnectionId) -> Result<Connection, EngineError> {
        if self.is_quick(id) {
            return Err(not_possible());
        }
        let connection = self.db()?.connection(id).await?;
        let keys_ok = match &connection.key {
            Some(key) => key.stored && key.certificate.is_none() && !key.public_key.is_empty(),
            None => connection.key_path.is_none(),
        };
        if connection.kind != ConnectionKind::Ssh
            || connection.auth_method == AuthMethod::Agent
            || connection.credential_id.is_some()
            || !keys_ok
        {
            return Err(not_possible());
        }
        for kind in [SecretKind::Password, SecretKind::Key] {
            if self.db()?.secret_source(id, kind).await?.is_some() {
                return Err(not_possible());
            }
        }
        Ok(connection)
    }

    /// Ends it when connection `id` does not lead where it did when the person was asked.
    async fn key_setup_route(&self, id: ConnectionId, route: &Route) -> Result<(), EngineError> {
        if self.stored_route(id).await?.as_ref() == Some(route) {
            Ok(())
        } else {
            Err(stale())
        }
    }

    /// The files of the connection's own user, on its own session, for this alone.
    async fn key_setup_sftp(
        &self,
        id: ConnectionId,
        route: &Route,
    ) -> Result<SftpVfs, EngineError> {
        let live = Box::pin(self.session(id, true)).await?;
        if live.route() != Some(route) {
            return Err(stale());
        }
        let lease = ChannelLease::new(Arc::clone(&live));
        let names = live.session.open_channel().await?;
        let files = live.session.open_channel().await?;
        let gone = live.session.closed_signal();
        // Its names are given, not looked up: whether the server folds case does not matter.
        let limits = SftpLimits::default();
        let sftp = SftpVfs::connect_as(names, files, limits, SftpCase::Sensitive).await?;
        Ok(sftp.ending_with(gone).holding(Box::new(lease)))
    }

    /// The new key into the vault, with its public half; never over a key that is there.
    async fn keep_new_key(
        &self,
        id: ConnectionId,
        key: &SecretString,
        public: &StoredKey,
    ) -> Result<(), EngineError> {
        {
            let _writes = self.inner.secret_writes.lock().await;
            if self.db()?.connection(id).await?.key.is_some() {
                return Err(stale());
            }
            let vault = self.vault_handle().await?;
            let cipher = vault.encrypt_str(&field(SecretKind::Key, &id.to_string()), key)?;
            self.db()?
                .store_connection_key(id, &cipher, public, None)
                .await
                .map_err(|error| self.secret_write_failed(error.into()))?;
        }
        self.publish(EngineEvent::ConnectionTree {
            item: TreeItem::Connection(id),
            change: TreeChange::Updated,
        });
        Ok(())
    }

    /// Signs in with the key alone, and makes it the connection's method when that worked.
    async fn adopt_key(&self, id: ConnectionId, route: &Route) -> Result<(), EngineError> {
        self.sign_in_with_key(id, route).await?;
        self.key_setup_route(id, route).await?;
        let mut prefs = self.session_prefs(id).await?;
        if !prefs.auth_order.contains(&AuthKind::Key) {
            prefs.auth_order.insert(0, AuthKind::Key);
            self.set_session_prefs(id, &prefs).await?;
        }
        let patch = ConnectionPatch {
            auth_method: Some(AuthMethod::Key),
            ..ConnectionPatch::default()
        };
        Box::pin(self.update_connection(id, &patch)).await?;
        Ok(())
    }

    /// One session of its own that offers the server the connection's stored key and nothing
    /// else; its jump hosts sign in as they always do.
    async fn sign_in_with_key(&self, id: ConnectionId, route: &Route) -> Result<(), EngineError> {
        let slot = self.inner.sessions.slot(id);
        let (cancel, _setup) = slot.begin_setup();
        let leases = self.lone_claim();
        let connection = self
            .with_shared_user(self.db()?.connection(id).await?)
            .await?;
        let login = Login {
            announce: true,
            cancel: &cancel,
            leases: &leases,
            key_alone: true,
        };
        let opened = Box::pin(self.open_chain(connection, login)).await;
        let result = match opened {
            Ok((session, way)) => {
                let by_key = matches!(session.auth(), AuthUsed::Key { .. });
                session.disconnect().await;
                if by_key && way.route.as_ref() == Some(route) {
                    Ok(())
                } else {
                    Err(stale())
                }
            }
            Err(error) => Err(error),
        };
        self.end_claim(&leases).await;
        result
    }
}

/// The comment of the key and its line: whose it is and since when, and no name of a person or a
/// computer.
fn comment() -> String {
    let today = TimeZone::system().to_datetime(Timestamp::now()).date();
    format!("rCommander {today}")
}

#[cfg(test)]
#[path = "key_setup_tests.rs"]
mod tests;
