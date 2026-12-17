//! `sudo` on the test servers (RC-120-78): the one command line `sftp::start_as_root` sends, acted
//! out as `sudo` and OpenSSH's `sftp-server` do it - the prompt and the answers on standard error,
//! the password read as a line of standard input, then SFTP on the same channel. Root's files are
//! another directory than the login's, so a test sees whose it was shown.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
};

use russh::{Channel, ChannelMsg, server::Msg};

use super::{SftpServe, sftp};

/// How the server's `sudo` answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SudoRule {
    /// `NOPASSWD`.
    Free,
    /// Asks for this password, three times at most.
    Password(String),
    /// `requiretty`: refuses a channel without a terminal.
    NeedsTerminal,
    /// The user is not in the sudoers file.
    NotAllowed,
    /// There is no `sudo`.
    Missing,
    /// `sudo` runs, the program it starts is gone.
    NoProgram,
}

/// The server's `sudo`, and what it was sent.
#[derive(Debug, Clone)]
pub struct Sudo {
    pub rule: SudoRule,
    /// The directory root sees as `/`.
    pub root: PathBuf,
    seen: Arc<Mutex<SudoSeen>>,
}

/// What reached `sudo`.
#[derive(Debug, Clone, Default)]
pub struct SudoSeen {
    /// Each command line, as it arrived.
    pub commands: Vec<String>,
    /// Each line read as a password.
    pub passwords: Vec<String>,
}

impl Sudo {
    /// `sudo` with `rule`; root sees `root` as `/`.
    #[must_use]
    pub fn new(rule: SudoRule, root: impl Into<PathBuf>) -> Self {
        Self {
            rule,
            root: root.into(),
            seen: Arc::default(),
        }
    }

    /// What was sent so far.
    #[must_use]
    pub fn seen(&self) -> SudoSeen {
        self.lock().clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, SudoSeen> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Whether `command` is one for [`run`].
pub(super) fn asks_for_sudo(command: &[u8]) -> bool {
    command.starts_with(b"env LC_ALL=C sudo ")
}

/// Runs `command` on `channel`, whose request was accepted.
pub(super) fn run(channel: Channel<Msg>, command: &[u8], serve: &SftpServe, sudo: Sudo) {
    let command = String::from_utf8_lossy(command).into_owned();
    sudo.lock().commands.push(command.clone());
    let serve = SftpServe {
        root: sudo.root.clone(),
        home: "/root".to_owned(),
        ..serve.clone()
    };
    tokio::spawn(async move {
        let mut channel = channel;
        match act(&mut channel, &command, &sudo).await {
            Ok(()) => {
                say(
                    &channel,
                    "session opened for local user root from [local]\r\n",
                )
                .await;
                sftp::serve(channel, serve);
            }
            Err((words, status)) => {
                say(&channel, words).await;
                let _ = channel.exit_status(status).await;
                let _ = channel.close().await;
            }
        }
    });
}

async fn say(channel: &Channel<Msg>, words: &str) {
    let _ = channel.extended_data(1, words.as_bytes()).await;
}

async fn act(
    channel: &mut Channel<Msg>,
    command: &str,
    sudo: &Sudo,
) -> Result<(), (&'static str, u32)> {
    let words: Vec<&str> = command.split(' ').collect();
    let prompt = words
        .iter()
        .position(|word| *word == "-p")
        .and_then(|at| words.get(at + 1));
    match &sudo.rule {
        SudoRule::Free => Ok(()),
        SudoRule::NeedsTerminal => Err(("sudo: sorry, you must have a tty to run sudo\n", 1)),
        SudoRule::NotAllowed => Err(("tester is not in the sudoers file.\n", 1)),
        SudoRule::Missing => Err(("env: 'sudo': No such file or directory\n", 127)),
        SudoRule::NoProgram => Err(("sudo: /usr/lib/openssh/sftp-server: command not found\n", 1)),
        SudoRule::Password(password) => {
            let Some(prompt) = prompt else {
                return Err(("sudo: a password is required\n", 1));
            };
            let mut input = Vec::new();
            for _ in 0..3 {
                say(channel, prompt).await;
                let Some(line) = line(channel, &mut input).await else {
                    return Err(("sudo: no password was provided\n", 1));
                };
                sudo.lock().passwords.push(line.clone());
                if line == *password {
                    return Ok(());
                }
                say(channel, "Sorry, try again.\n").await;
            }
            Err(("sudo: 3 incorrect password attempts\n", 1))
        }
    }
}

/// The next line of the channel's input; `None` when it ends first.
async fn line(channel: &mut Channel<Msg>, input: &mut Vec<u8>) -> Option<String> {
    loop {
        if let Some(end) = input.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = input.drain(..=end).collect();
            return Some(String::from_utf8_lossy(&line[..end]).into_owned());
        }
        match channel.wait().await? {
            ChannelMsg::Data { data } => input.extend_from_slice(&data),
            ChannelMsg::Eof | ChannelMsg::Close => return None,
            _ => {}
        }
    }
}
