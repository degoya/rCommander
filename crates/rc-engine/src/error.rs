//! The engine's errors, each with a stable code. The own variants of one area are a group of
//! their own under `error/` (RC-110-35), carried transparently; their codes stay in `codes.rs`.

use rc_checksum::ChecksumError;
use rc_db::{BackupError, DbError, connections::ConnectionError, login_scripts::LoginScriptError};
use rc_ops::OpsError;
use rc_remote::login_script::ScriptInvalid;
use rc_remote::{AgentError, FtpError, SftpError, SshError};
use rc_rename::RenameError;
use rc_term::TermError;
use rc_vault::VaultError;
use rc_vfs::VfsError;

use crate::ConnectionId;

mod codes;
mod compare;
mod convert;
mod import;
mod multi_rename;
mod session;
mod settings;

pub use compare::CompareError;
pub use import::ImportError;
pub use multi_rename::MultiRenameError;
pub use session::SessionError;
pub use settings::SettingsError;

/// What went wrong running a command.
///
/// [`EngineError::code`] is the stable machine-readable form: the GUI looks its message up under
/// that key in the i18n catalogue, the MCP server returns it to agents. A code never changes
/// once released; a file-system failure keeps the code of its [`VfsError`], a refusal of the
/// connection tree that of its [`ConnectionError`], a refused or failed operation that of its
/// [`OpsError`].
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum EngineError {
    /// The file system refused or failed.
    #[error(transparent)]
    Vfs(#[from] VfsError),
    /// The operations queue refused or failed.
    #[error(transparent)]
    Ops(#[from] OpsError),
    /// A name given for a panel entry is not among its entries.
    #[error("no entry named {name:?} in the panel")]
    EntryNotFound { name: String },
    /// A cursor index past the panel's last entry.
    #[error("index {index} is outside the panel's {len} entries")]
    CursorOutOfRange { index: usize, len: usize },
    /// No file system is open for the location's backend.
    #[error("no file system is open for this location")]
    BackendUnavailable,
    /// The location is on a connection whose tab came back at the start and that nobody opened yet
    /// (RC-130-14): only opening the tab connects.
    #[error("this folder is not connected yet: its tab came back at the start; open the tab first")]
    NotConnected,
    /// A command needs a secret and the vault is locked; only the GUI can unlock it.
    #[error("the vault is locked; only the person can unlock it, in the rCommander window")]
    VaultLocked,
    /// A terminal refused or failed; keeps the code of its [`TermError`].
    #[error(transparent)]
    Term(#[from] TermError),
    /// No database is attached to the engine ([`crate::Engine::attach_db`]).
    #[error("the database is not open")]
    DatabaseUnavailable,
    /// The connection tree refused the change or its database failed.
    #[error(transparent)]
    Connection(#[from] ConnectionError),
    /// A [`crate::CommandClass::GuiOnly`] command reached [`crate::Engine::dispatch_mcp`].
    #[error("{command} is a decision for a person in the rCommander window; MCP cannot run it")]
    GuiOnly { command: &'static str },
    /// The database failed.
    #[error(transparent)]
    Database(#[from] DbError),
    /// The SSH server's key is not trusted yet. The fingerprint is public - it is what a person
    /// compares - and only the app can confirm it.
    #[error(
        "the SSH server {host}:{port} is not trusted yet ({algorithm} {fingerprint}); a person \
         has to confirm its key in the rCommander window"
    )]
    HostKeyUnknown {
        host: String,
        port: u16,
        algorithm: String,
        fingerprint: String,
    },
    /// The SSH server presented another key than the stored one: stopped. Only the app can
    /// replace the stored key, by an action of its own.
    #[error(
        "the SSH server {host}:{port} presented another {algorithm} key ({fingerprint}) than the \
         stored one ({stored_fingerprint}); the connection is stopped, only a person can replace \
         the stored key in the rCommander window"
    )]
    HostKeyChanged {
        host: String,
        port: u16,
        algorithm: String,
        fingerprint: String,
        stored_fingerprint: String,
    },
    /// The SSH server presented a key a `known_hosts` file revoked: a hard stop, no question
    /// (RC-080-67).
    #[error("the SSH server {host}:{port} presented a revoked {algorithm} key ({fingerprint})")]
    HostKeyRevoked {
        host: String,
        port: u16,
        algorithm: String,
        fingerprint: String,
    },
    /// The stored key changed since the question was asked; nothing was replaced.
    #[error("the stored host key changed since it was shown")]
    HostKeyStale,
    /// No open host-key question has this id (answered, replaced or never asked).
    #[error("no open host key question {question}")]
    HostKeyQuestionNotFound { question: u64 },
    /// `hostkeys.replace` on a question about an unknown key, which has nothing to replace.
    #[error("host key question {question} is about an unknown key, not a changed one")]
    HostKeyNotChanged { question: u64 },
    /// No stored host key has this id.
    #[error("no stored host key {id}")]
    KnownHostNotFound { id: i64 },
    /// A `known_hosts` file to import cannot be read.
    #[error("cannot read {path}: {source}")]
    KnownHostsUnreadable {
        path: String,
        #[source]
        source: std::io::Error,
    },
    /// A backup or a restore failed; keeps the code of its [`BackupError`].
    #[error(transparent)]
    Backup(#[from] BackupError),
    /// An export or an import of settings and connections failed (RC-080-19); keeps the code of
    /// its [`crate::exchange::ExchangeError`].
    #[error(transparent)]
    Exchange(#[from] crate::exchange::ExchangeError),
    /// A setting or a retention limit is unknown, protected or does not fit (RC-110-35's group);
    /// keeps its variant's code.
    #[error(transparent)]
    Settings(#[from] SettingsError),
    /// No SSH agent answered; keeps the code of its [`AgentError`].
    #[error(transparent)]
    Agent(#[from] AgentError),
    /// The vault refused or failed; keeps the code of its [`VaultError`] (a locked vault is
    /// [`EngineError::VaultLocked`]).
    #[error(transparent)]
    Vault(VaultError),
    /// A new master password shorter than the minimum.
    #[error("the master password needs at least {min} characters")]
    MasterPasswordTooShort { min: usize },
    /// An empty password, key or passphrase to store.
    #[error("there is nothing to store: the secret is empty")]
    SecretEmpty,
    /// Not an OpenSSH, PEM, PKCS#8 or PuTTY private key, or a damaged one.
    #[error("this is not an OpenSSH, PEM, PKCS#8 or PuTTY private key")]
    KeyFormatUnknown,
    /// The key file is encrypted and no passphrase was given.
    #[error("the private key is encrypted; enter its passphrase")]
    KeyPassphraseNeeded,
    /// The passphrase does not open the key file.
    #[error("the passphrase does not open this private key")]
    KeyPassphraseWrong,
    /// A private key is taken into the vault from its file (`secrets.import_key`), checked
    /// with its passphrase, never set as text.
    #[error("a private key is taken into the vault from its file, with secrets.import_key")]
    KeyImportOnly,
    /// A one-time code seed to store is no `otpauth://totp/` URI or Base32 secret (RC-060-08);
    /// `reason` names what is wrong, never the secret.
    #[error("this is no one-time code seed: {reason}")]
    TotpSeedInvalid { reason: String },
    /// A key file to import cannot be read.
    #[error("cannot read {path}: {source}")]
    KeyFileUnreadable {
        path: String,
        #[source]
        source: std::io::Error,
    },
    /// A key file to take into the vault is not a local file: a share, a device path, a URL or
    /// a relative path. Only a drive or absolute path, or a WSL distribution's share, is read.
    #[error("{path} is not a key file on this computer; only a local one is taken into the vault")]
    KeyPathRefused { path: String },
    /// An import of an ssh_config, of Total Commander's files or of a Remote Desktop Manager
    /// export was refused or did not read (RC-110-35's group); keeps its variant's code.
    #[error(transparent)]
    Import(#[from] ImportError),
    /// A search cannot run as asked: a pattern that does not compile, an empty content text,
    /// a cursor of another search, too many start folders.
    #[error("invalid search: {reason}")]
    InvalidSearch { reason: String },
    /// The caller cancelled a long-running comparison.
    #[error("cancelled")]
    Cancelled,
    /// A comparison of two files or a synchronization of two folders cannot go on (RC-110-35's
    /// group); keeps its variant's code.
    #[error(transparent)]
    Compare(#[from] CompareError),
    /// An MCP dispatch would read a file whose contents never leave through MCP (a key, a
    /// credential file, rCommander's own data; `read_guard.rs`); nothing of it was read.
    #[error(
        "{path} is {reason}: its contents are never shown through MCP. A person can open it in \
         rCommander."
    )]
    SensitivePath { path: String, reason: &'static str },
    /// An MCP command would change where a connection with stored secrets connects (host,
    /// port, kind or user): the secrets would go to the new endpoint. The same for a jump host such
    /// a connection goes through (RC-130-78). Or it would give one behind
    /// a proxy another way (RC-130-76). Only a person changes it, in the window.
    #[error(
        "connection {id} has stored secrets, is a jump host for one that has or goes through a proxy: \
         where it connects and the way there change only in rCommander's window"
    )]
    EndpointChangeNeedsGui { id: i64 },
    /// Hashing, a checksum file, split or combine failed; keeps the code of its [`ChecksumError`].
    #[error(transparent)]
    Checksum(#[from] ChecksumError),
    /// `file.open`: the system could not start or open the file.
    #[error("the system could not open {name:?}")]
    OpenFailed { name: String },
    /// `panel.change_drive` named no entry of the drive bar.
    #[error("there is no drive {drive:?} in the drive bar")]
    DriveNotFound { drive: String },
    /// The drive has no medium, cannot be reached or did not answer in time; the panel stays.
    #[error("drive {drive} is not ready")]
    DriveNotReady { drive: String },
    /// A multi-rename rule that does not work, or a plan with conflicts (nothing was renamed);
    /// keeps the code of its [`RenameError`].
    #[error(transparent)]
    Rename(#[from] RenameError),
    /// A multi-rename, its undo or a preset of it cannot go on (RC-110-35's group); keeps its
    /// variant's code; a rule's own refusal is [`EngineError::Rename`].
    #[error(transparent)]
    MultiRename(#[from] MultiRenameError),
    /// The login scripts refused the change or their database failed; keeps the code of its
    /// [`LoginScriptError`].
    #[error(transparent)]
    LoginScript(#[from] LoginScriptError),
    /// A login script breaks a bound or does not read; keeps the code of its [`ScriptInvalid`].
    #[error(transparent)]
    LoginScriptInvalid(#[from] ScriptInvalid),
    /// An SSH session failed; keeps the code of its [`SshError`] (a locked vault, a refused host
    /// key, a key that does not open and a cancel are the engine's own variants,
    /// `sessions/sources.rs`).
    #[error(transparent)]
    Ssh(SshError),
    /// An SSH, SFTP or FTP session request names no fitting connection or is out of bounds
    /// (RC-110-35's group); keeps its variant's code.
    #[error(transparent)]
    Session(#[from] SessionError),
    /// No FTP session came about (unreachable, login refused, untrusted certificate); keeps the
    /// code of its [`FtpError`].
    #[error(transparent)]
    Ftp(#[from] FtpError),
    /// The connection logs in with a password and none is stored; only the person stores it,
    /// in rCommander.
    #[error(
        "no password is stored for connection {connection}; the person stores it in rCommander"
    )]
    PasswordNotStored { connection: ConnectionId },
    /// The connection's login script sends its password and none is stored: the window asks for
    /// it before the server is reached (RC-120-76), an MCP call never gets this.
    #[error(
        "the login script of \"{name}\" sends the connection's password and none is stored; \
         the person enters it in rCommander"
    )]
    LoginPasswordNeeded {
        connection: ConnectionId,
        name: String,
    },
    /// No MCP question with this id waits (answered, timed out, given up or never asked).
    #[error("no open MCP question {question}")]
    McpQuestionNotFound { question: u64 },
    /// "Allow for this session" answers only a question that offered it (RC-010-27).
    #[error("MCP question {question} cannot be allowed for the session; it did not offer that")]
    McpAnswerNotOffered { question: u64 },
    /// A tab, folder-history or hotlist command was refused; keeps its error's code.
    #[error(transparent)]
    Tabs(crate::TabsError),
    /// A command line that does not run: blank, too long or with a control character. The line
    /// itself is never repeated - it may hold a password.
    #[error("the command line cannot run: {reason}")]
    CommandLineInvalid { reason: &'static str },
    /// A command line outside a local folder: inside an archive or on a server.
    #[error("the command line runs only in a local folder")]
    CommandLineLocalOnly,
    /// The system's shell did not start.
    #[error("the command line's shell did not start: {source}")]
    CommandLineFailed {
        #[source]
        source: std::io::Error,
    },
    /// A quick filter that is too long or holds a control character.
    #[error("invalid filter: {reason}")]
    FilterInvalid { reason: &'static str },
    /// A change inside an archive other than adding and removing entries: those are F5 into an
    /// archive and F8 inside one (`archive.add`, `archive.delete`, RC-110-05).
    #[error(
        "an archive is changed only by adding to it (F5, archive.add) or deleting from it (F8, archive.delete)"
    )]
    ArchiveReadOnly,
    /// The file is no archive rCommander reads.
    #[error("{name} is not an archive rCommander reads")]
    NotAnArchive { name: String },
    /// A properties command (RC-020-06) misses what it needs or got what it cannot take.
    #[error("{reason}")]
    PropertyInvalid { reason: &'static str },
    /// A comment has a character its `descript.ion`'s encoding lacks; nothing is written.
    #[error("the comment has a character the folder's descript.ion ({encoding}) cannot hold")]
    CommentNotEncodable { encoding: &'static str },
    /// No SFTP session came about on an SSH connection (no subsystem, a timeout, a lost
    /// channel); keeps the code of its [`SftpError`].
    #[error(transparent)]
    Sftp(#[from] SftpError),
    /// An FTPS certificate refused, or a decision about one that failed; keeps the code of its
    /// [`crate::CertificateError`].
    #[error(transparent)]
    Certificate(crate::CertificateError),
    /// A network drive refused or failed (RC-010-16); keeps its error's code.
    #[error(transparent)]
    NetworkDrive(crate::NetworkDriveError),
    /// No saved transfer list has this id (RC-010-15).
    #[error("no saved queue list {saved}")]
    SavedQueueNotFound { saved: i64 },
    /// An MCP call's saved list changed after its class was judged on it (RC-080-66).
    #[error("the saved queue list {saved} changed after the call was judged; nothing was loaded")]
    SavedQueueChanged { saved: i64 },
    /// The list holds no job that can be saved: copies and moves are.
    #[error("the queue list holds no copy or move to save")]
    QueueListEmpty,
    /// A `plugins.*` command failed (RC-100-09); keeps the code of its [`crate::PluginAdminError`].
    #[error(transparent)]
    Plugin(crate::PluginAdminError),
    /// A secret source failed or a reference to one was refused (RC-100-34); keeps the code of
    /// its [`crate::SecretSourceError`].
    #[error(transparent)]
    SecretSource(crate::SecretSourceError),
    /// An update command was refused or failed (RC-100-05, RC-100-06); keeps the code of its
    /// [`crate::UpdateRefusal`].
    #[error(transparent)]
    Update(crate::UpdateRefusal),
    /// No colour theme has this id, or none this system offers (RC-100-50).
    #[error("there is no theme {id:?}")]
    ThemeUnknown { id: String },
    /// The theme is of the other mode than the one it was chosen or saved for.
    #[error("theme {id:?} is not a {mode} theme")]
    ThemeWrongMode { id: String, mode: &'static str },
    /// A built-in theme is neither changed nor deleted; Duplicate makes an own one of it.
    #[error("theme {id:?} is built in; duplicate it to change it")]
    ThemeBuiltin { id: String },
    /// A mode draws with the theme; another is chosen before it is deleted.
    #[error("theme {id:?} is chosen; choose another before deleting it")]
    ThemeInUse { id: String },
    /// Another own theme has this name (case does not count).
    #[error("another theme is named {name:?}")]
    ThemeNameTaken { name: String },
    /// A theme to save that does not fit: no name, an unknown token, a colour no `#rrggbb`.
    #[error("the theme does not fit: {reason}")]
    ThemeInvalid { reason: String },
    /// A written `file://` location [`crate::file_url`] does not read (RC-120-51): another host
    /// than this machine, no absolute path, a raw `?` or `#`, an escape that is no text.
    #[error("this file:// location is not read: {reason}")]
    LocationInvalid { reason: &'static str },
    /// An MCP call the person allowed found a panel in another folder than the question showed
    /// (RC-080-34): the names it carries would mean other entries there.
    #[error(
        "the {panel} panel shows another folder than when the person was asked; nothing was done. \
         Call again, and the person is asked about the folder it shows now"
    )]
    PanelChanged { panel: &'static str },
    /// A delete out of a duplicate result would leave `groups` of its groups no copy that is as
    /// the search compared it (RC-130-53); nothing was submitted. `names`: the first files.
    #[error(
        "{groups} duplicate group(s) would keep no unchanged copy, with {}; nothing was deleted. \
         Only delete_last_copies deletes them all the same",
        quoted(.names)
    )]
    LastCopies { groups: usize, names: Vec<String> },
    /// A workspace or its spec was refused (RC-100-68); keeps its error's code.
    #[error(transparent)]
    Workspace(crate::WorkspaceError),
    /// An inventory source refused or its sync failed (RC-100-39); keeps its error's code.
    #[error(transparent)]
    Inventory(crate::inventory::InventorySourceError),
    /// A connection of a connection plugin refused (RC-130-09); keeps its error's code.
    #[error(transparent)]
    PluginConnection(crate::PluginConnectionsError),
    /// A jump host failed (RC-110-03): `hop` its name, `index` of `total` its place; keeps the code.
    #[error("jump host {hop} (hop {index} of {total}): {source}")]
    Hop {
        hop: String,
        index: usize,
        total: usize,
        source: Box<EngineError>,
    },
    /// A port forward did not start or failed (RC-110-03); keeps its error's code.
    #[error(transparent)]
    Forward(crate::ForwardError),
    /// A column set or its spec was refused (RC-100-90); keeps its error's code.
    #[error(transparent)]
    ColumnSet(crate::ColumnSetError),
    /// A search's plugin-field condition was refused (RC-130-01); keeps its error's code.
    #[error(transparent)]
    SearchField(crate::search::SearchFieldError),
    #[error(transparent)]
    SavedSearch(crate::search::SavedSearchError),
    /// An own command, a Start menu row or a start as administrator refused (RC-100-86).
    #[error(transparent)]
    UserCommand(crate::UserCommandError),
    /// A server file was not opened or uploaded for editing (RC-110-01); keeps its error's code.
    #[error(transparent)]
    RemoteEdit(crate::RemoteEditError),
    /// A command of the virus check did nothing (RC-130-63); keeps its error's code.
    #[error(transparent)]
    Scan(crate::ScanError),
    /// The system's keychain could not be used (RC-130-104); keeps the code of its
    /// [`crate::KeychainError`].
    #[error(transparent)]
    Keychain(crate::KeychainError),
}

/// `names` for an error's text: quoted, control characters spelled out.
fn quoted(names: &[String]) -> String {
    let names: Vec<String> = names.iter().map(|name| format!("{name:?}")).collect();
    names.join(", ")
}

impl EngineError {
    /// What a plugin says of its failure, in its own words (RC-120-41): shown with its name.
    #[must_use]
    pub fn plugin_words(&self) -> Option<&rc_vfs::PluginWords> {
        match self {
            Self::Vfs(error) | Self::Ops(OpsError::Vfs(error)) => error.plugin_words(),
            Self::SecretSource(error) => error.plugin_words(),
            Self::Hop { source, .. } => source.plugin_words(),
            _ => None,
        }
    }

    /// Why the virus scanner could not be asked, beside the code `scan_no_scanner` (RC-130-63).
    #[must_use]
    pub fn scan_reason(&self) -> Option<rc_scan::Reason> {
        match self {
            Self::Ops(error) => error.scan_reason(),
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
