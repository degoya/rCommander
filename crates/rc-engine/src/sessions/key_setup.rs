//! What "Set up key sign-in" asks a person and answers (RC-130-82), and the one question that may
//! be open. The work is in `commands/key_setup.rs`.

use std::{
    fmt,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use rc_remote::sftp::{KeyLook, KeyStop, KeyWritten};
use rc_vault::SecretString;
use serde::{Deserialize, Serialize};

use super::Route;
use crate::recover::LockOrRecover as _;
use crate::{ConnectionId, StoredKey};

/// What the window shows before anything is written on the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeySetupPlan {
    /// The question `connections.key_setup_answer` answers.
    pub question: u64,
    pub connection_id: ConnectionId,
    pub name: String,
    /// Empty when the connection names no user.
    pub user: String,
    pub host: String,
    pub port: u16,
    /// The jump hosts' names, the first one first.
    pub hops: Vec<String>,
    /// The line for `~/.ssh/authorized_keys`, exactly as it is written.
    pub line: String,
    /// Whether the key is made for this; otherwise the connection's stored key is used.
    pub new_key: bool,
    pub step: KeySetupStep,
}

/// What a yes does about the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeySetupStep {
    /// The line is appended.
    Append,
    /// The key is there; nothing is written on the server.
    Present,
    /// rCommander writes nothing on the server; the person enters the line, and a yes tries it.
    ByHand(KeyStop),
}

impl From<KeyLook> for KeySetupStep {
    fn from(look: KeyLook) -> Self {
        match look {
            KeyLook::Absent => Self::Append,
            KeyLook::Present => Self::Present,
            KeyLook::Stop(stop) => Self::ByHand(stop),
        }
    }
}

/// What became of the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyLineState {
    Added,
    /// It was there; nothing was written.
    Present,
    /// rCommander wrote nothing.
    ByHand(KeyStop),
    /// The server did not take it.
    Refused,
    /// The connection broke off at the write: it may be there.
    Unknown,
}

impl From<KeyWritten> for KeyLineState {
    fn from(written: KeyWritten) -> Self {
        match written {
            KeyWritten::Added => Self::Added,
            KeyWritten::Present => Self::Present,
            KeyWritten::Stop(stop) => Self::ByHand(stop),
            KeyWritten::Refused => Self::Refused,
            KeyWritten::Unknown => Self::Unknown,
        }
    }
}

/// How it ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeySetupReport {
    pub connection_id: ConnectionId,
    pub name: String,
    pub line: String,
    pub state: KeyLineState,
    pub sign_in: KeySignIn,
}

/// The sign-in with the key alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeySignIn {
    /// It worked: the connection signs in with the key from now on.
    Works,
    /// It failed with this error code; the connection signs in as before.
    Failed(String),
    /// Not tried: the line is not on the server. The connection signs in as before.
    NotTried,
}

/// The answer of the two commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum KeySetupOutcome {
    /// `connections.key_setup`: the question; nothing was changed anywhere.
    Asked(KeySetupPlan),
    /// `connections.key_setup_answer` with a no: nothing was changed anywhere.
    Dropped,
    /// `connections.key_setup_answer` with a yes.
    Done(KeySetupReport),
}

/// A question waiting for its answer.
pub(crate) struct AskedKey {
    pub connection: ConnectionId,
    /// Where the connection led when the person was asked.
    pub route: Route,
    /// The private key made for this, in memory only; `None` when the connection has one stored.
    pub new_key: Option<SecretString>,
    pub public: StoredKey,
    pub line: String,
    pub step: KeySetupStep,
}

/// The key is named by its fingerprint, never shown.
impl fmt::Debug for AskedKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AskedKey")
            .field("connection", &self.connection)
            .field("new_key", &self.new_key.is_some())
            .field("fingerprint", &self.public.fingerprint)
            .field("step", &self.step)
            .finish_non_exhaustive()
    }
}

/// The question that is open; a new one takes its place, and its key goes with it.
#[derive(Default)]
pub(crate) struct KeySetupDesk {
    last: AtomicU64,
    open: Mutex<Option<(u64, AskedKey)>>,
}

impl KeySetupDesk {
    /// Opens the question and answers its number.
    pub(crate) fn ask(&self, asked: AskedKey) -> u64 {
        let question = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        *self.open.lock_or_recover("key_setup") = Some((question, asked));
        question
    }

    /// Takes the question `question` out; `None` when another one or none is open.
    pub(crate) fn take(&self, question: u64) -> Option<AskedKey> {
        self.open
            .lock_or_recover("key_setup")
            .take_if(|(open, _)| *open == question)
            .map(|(_, asked)| asked)
    }
}
