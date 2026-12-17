//! The server's files as root (RC-120-78): its own `sftp-server`, started by `sudo` on an `exec`
//! channel, with SFTP spoken over that channel as over the subsystem's.
//!
//! - **The command** is fixed but for two words: the program's path - one of [`PLACES`], looked up
//!   over the login's own SFTP, or the one the connection names, held to [`ServerPath`]'s letters -
//!   and a prompt of our own random letters. Neither can mean anything to any shell.
//! - **The password** goes over standard input only, only after that prompt appeared, and once: a
//!   second prompt means it was wrong, and the channel closes before `sudo` reads anything more.
//!   It is never in the command, a log line or an error. `sudo -n` is tried first by the caller
//!   ([`start_as_root`] without a password), so a server that asks for none is sent none.
//! - **Nothing is sent before the program runs.** `sftp-server -e -l INFO` names the user it serves
//!   on standard error as it starts; only then does the first SFTP packet go out, so `sudo` can
//!   never take a packet for another attempt at the password.
//! - The server's own words decide only which [`RootError`] it is; none of them is passed on.

use std::path::Path;

use rc_vfs::Vfs;
use russh::{ChannelMsg, ChannelStream, client::Msg};
use secrecy::{ExposeSecret as _, SecretString, zeroize::Zeroizing};
use tokio::time::timeout;

use super::{SftpError, SftpLimits, SftpVfs};
use crate::ssh::SshChannel;

/// Where the distributions keep OpenSSH's `sftp-server`.
pub const PLACES: [&str; 4] = [
    // Debian, Ubuntu
    "/usr/lib/openssh/sftp-server",
    // RHEL, Fedora
    "/usr/libexec/openssh/sftp-server",
    // SUSE, Alpine, Arch
    "/usr/lib/ssh/sftp-server",
    // SUSE since it has a libexec
    "/usr/libexec/ssh/sftp-server",
];

/// The server has no `sudo`.
pub const ROOT_NO_SUDO: &str = "root_files_no_sudo";
/// `sudo` does not let the user start the SFTP server.
pub const ROOT_NOT_ALLOWED: &str = "root_files_not_allowed";
/// `sudo` wants a password and none was given.
pub const ROOT_PASSWORD_NEEDED: &str = "root_files_password_needed";
/// `sudo` refused the password.
pub const ROOT_WRONG_PASSWORD: &str = "root_files_wrong_password";
/// `sudo` runs from a terminal only (`requiretty`).
pub const ROOT_NEEDS_TERMINAL: &str = "root_files_needs_terminal";
/// The server's `sftp-server` is at none of the known places, or not at the one given.
pub const ROOT_NO_SFTP_SERVER: &str = "root_files_no_sftp_server";
/// `sudo` or the SFTP server ended for another reason, or never answered.
pub const ROOT_REFUSED: &str = "root_files_refused";

/// Why the files cannot be shown as root. The login's own files are never shown in their place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RootError {
    #[error("the server has no sudo")]
    NoSudo,
    #[error("sudo does not allow this user to start the SFTP server as root")]
    NotAllowed,
    #[error("sudo asks for a password")]
    PasswordNeeded,
    #[error("sudo did not accept the password")]
    WrongPassword,
    #[error("sudo on this server runs from a terminal only (requiretty)")]
    NeedsTerminal,
    #[error("the server's sftp-server program was not found")]
    NoSftpServer,
    #[error("the server did not start its SFTP server as root")]
    Refused,
}

impl RootError {
    /// Every code, in declaration order.
    pub const ALL_CODES: &[&str] = &[
        ROOT_NO_SUDO,
        ROOT_NOT_ALLOWED,
        ROOT_PASSWORD_NEEDED,
        ROOT_WRONG_PASSWORD,
        ROOT_NEEDS_TERMINAL,
        ROOT_NO_SFTP_SERVER,
        ROOT_REFUSED,
    ];

    /// The stable code.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::NoSudo => ROOT_NO_SUDO,
            Self::NotAllowed => ROOT_NOT_ALLOWED,
            Self::PasswordNeeded => ROOT_PASSWORD_NEEDED,
            Self::WrongPassword => ROOT_WRONG_PASSWORD,
            Self::NeedsTerminal => ROOT_NEEDS_TERMINAL,
            Self::NoSftpServer => ROOT_NO_SFTP_SERVER,
            Self::Refused => ROOT_REFUSED,
        }
    }
}

/// The path of a server's `sftp-server`, safe as a word of any shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerPath(String);

impl ServerPath {
    /// `text` as a path: absolute, of ASCII letters, digits and `/ . _ + -` only, without `..`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let plain = text.starts_with('/')
            && text.len() <= 255
            && !text.ends_with('/')
            && text
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/._+-".contains(&b))
            && text.split('/').all(|part| part != "..");
        plain.then(|| Self(text.to_owned()))
    }

    /// The program on the server `login` shows: `own` when the connection names one, else the
    /// first of [`PLACES`] that is a file. Looked up over SFTP, so no shell is asked.
    ///
    /// # Errors
    ///
    /// [`RootError::NoSftpServer`] when there is none; a lost connection as itself.
    pub async fn find(login: &SftpVfs, own: Option<&str>) -> Result<Self, SftpError> {
        let candidates: Vec<&str> = own.map_or_else(|| PLACES.to_vec(), |own| vec![own]);
        for candidate in candidates {
            let Some(path) = Self::parse(candidate) else {
                continue;
            };
            match login.stat(Path::new(candidate)).await {
                Ok(entry) if !entry.is_dir_like() => return Ok(path),
                _ if login.is_closed() => return Err(SftpError::ConnectionLost),
                _ => {}
            }
        }
        Err(RootError::NoSftpServer.into())
    }
}

/// The SFTP server running as root on a channel, nothing sent to it yet.
pub struct RootChannel(pub(super) ChannelStream<Msg>);

/// Starts `server` as root on `channel`, a fresh session channel: with `password` when `sudo` asks
/// for one, without it as `sudo -n`, which never asks.
///
/// # Errors
///
/// A [`RootError`]; [`SftpError::ConnectionLost`] when the channel goes away first.
pub async fn start_as_root(
    mut channel: SshChannel,
    server: &ServerPath,
    password: Option<&SecretString>,
    limits: &SftpLimits,
) -> Result<RootChannel, SftpError> {
    let prompt = format!("rc{:032x}", rand::random::<u128>());
    let command = command(server, password.is_some().then_some(prompt.as_str()));
    let run = async {
        channel
            .exec(true, command)
            .await
            .map_err(|_| SftpError::ConnectionLost)?;
        until_served(&mut channel, &prompt, password).await
    };
    let served = timeout(limits.request_timeout, run)
        .await
        .unwrap_or(Err(RootError::Refused.into()));
    match served {
        Ok(()) => Ok(RootChannel(channel.into_stream())),
        Err(error) => {
            // Closed at once: what still reads there is sudo, waiting for another password.
            let _ = channel.close().await;
            Err(error)
        }
    }
}

/// The command line; `env` sets the language of `sudo`'s answers in every shell alike.
fn command(server: &ServerPath, prompt: Option<&str>) -> String {
    let ask = prompt.map_or_else(|| "-n".to_owned(), |prompt| format!("-S -p {prompt}"));
    format!("env LC_ALL=C sudo {ask} -u root -- {} -e -l INFO", server.0)
}

/// How much of the server's standard error is kept while it starts.
const KEPT: usize = 16 * 1024;
/// What `sftp-server` writes as it starts.
const SERVED: &str = "session opened for local user root";

async fn until_served(
    channel: &mut SshChannel,
    prompt: &str,
    password: Option<&SecretString>,
) -> Result<(), SftpError> {
    let mut said = String::new();
    let mut exit = None;
    let mut sent = false;
    loop {
        match channel.wait().await {
            // Standard error (RFC 4254, 5.2). What a login shell prints before it is dropped.
            Some(ChannelMsg::ExtendedData { data, ext: 1 }) => {
                said.push_str(&String::from_utf8_lossy(&data));
                if said.contains(SERVED) {
                    return Ok(());
                }
                if let Some(at) = said.find(prompt) {
                    let Some(password) = password.filter(|_| !sent) else {
                        return Err(RootError::WrongPassword.into());
                    };
                    said.drain(..at + prompt.len());
                    answer(channel, password).await?;
                    sent = true;
                }
                if said.len() > KEPT {
                    return Err(RootError::Refused.into());
                }
            }
            Some(ChannelMsg::ExitStatus { exit_status }) => exit = Some(exit_status),
            Some(ChannelMsg::Failure) => return Err(RootError::Refused.into()),
            Some(ChannelMsg::Close) => return Err(reason(&said, exit, sent).into()),
            None if exit.is_some() => return Err(reason(&said, exit, sent).into()),
            None => return Err(SftpError::ConnectionLost),
            Some(_) => {}
        }
    }
}

/// The password and the end of its line, once. One that holds a line end would be read as two.
async fn answer(channel: &SshChannel, password: &SecretString) -> Result<(), SftpError> {
    let password = password.expose_secret();
    if password.contains(['\n', '\r', '\0']) {
        return Err(RootError::WrongPassword.into());
    }
    let mut line = Zeroizing::new(Vec::with_capacity(password.len() + 1));
    line.extend_from_slice(password.as_bytes());
    line.push(b'\n');
    channel
        .data(line.as_slice())
        .await
        .map_err(|_| SftpError::ConnectionLost)
}

/// Why `sudo` ended, by its words in the C locale and its exit status.
fn reason(said: &str, exit: Option<u32>, sent: bool) -> RootError {
    let said = said.to_ascii_lowercase();
    let says = |words: &[&str]| words.iter().any(|word| said.contains(word));
    if says(&["must have a tty", "no tty present"]) {
        RootError::NeedsTerminal
    } else if says(&[
        "not in the sudoers",
        "is not allowed to",
        "may not run sudo",
    ]) {
        RootError::NotAllowed
    } else if sent
        && says(&[
            "incorrect password",
            "try again",
            "incorrect authentication",
        ])
    {
        RootError::WrongPassword
    } else if !sent && says(&["password is required", "authentication is required"]) {
        RootError::PasswordNeeded
    } else if exit == Some(127) {
        RootError::NoSudo
    } else if says(&[
        "sftp-server: command not found",
        "no such file or directory",
    ]) {
        RootError::NoSftpServer
    } else {
        RootError::Refused
    }
}

#[cfg(test)]
#[path = "root_tests.rs"]
mod tests;
