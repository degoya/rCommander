//! rCommander's GUI-free core: the two panels, the command registry every user action goes
//! through, and the event stream the GUI and the MCP server both watch.
//!
//! An [`Engine`] is cheap to clone (one `Arc` inside) and `Send + Sync`: the GUI holds one, the
//! MCP server another, and both see the same panels. Every change goes through
//! [`Engine::dispatch`] with a [`Command`] and is announced as an [`EngineEvent`] on the
//! broadcast channel of [`Engine::subscribe`], so an MCP `navigate` moves the panel the GUI
//! shows. Headless (`rcommander mcp` without a window) is the same engine with no GUI attached.
//!
//! The engine also owns the terminal sessions (`rc-term`): each belongs to a panel, which shows
//! one of them in place of its file list (RC-040-03); the `terminal.*` commands open, drive, show
//! and close them, `panel.toggle_terminal` and `panel.show_files` switch a panel's view. A panel
//! and its terminal follow each other's folder (RC-040-04, `commands/terminal_sync.rs`).
//! The database is attached once ([`Engine::attach_db`]): the SSH host-key trust store lives
//! there, and [`Engine::check_host_key`] is the gate every SSH connection passes; the
//! `diagnostics.*` commands read and clear its error log and change its retention limits there;
//! the `db.*` commands back it up and stage a restore.
//! Stored secrets are read only through [`Engine::resolve_secret`], which never asks a person by
//! itself (`secrets.rs`). The SSH agents' keys are listed by `agent.list_identities`, which never
//! touches the vault.
//! The SSH sessions of the connections are pooled here (`sessions.rs`, RC-060-01): one per
//! connection, every channel on it, `connections.connect`, `.disconnect` and `.test` steer them,
//! [`Engine::ssh_channel`] opens a channel for SFTP, the terminal and commands; `ssh.exec` runs
//! one command on one (RC-060-04).
//! `terminal.open_ssh` (RC-060-03) runs a shell on such a channel in a panel's terminal - an
//! SFTP panel's toggle opens one in the panel's folder - and plays the connection's login script
//! on it before the person types ([`LoginScriptRun`]).
//! The file search ([`search`]) walks any backend: `files.search` answers it page by page,
//! [`Engine::start_search`] streams it to the find-files dialog. A panel's flat view
//! ([`FlatView`]: Ctrl+B's branch view, search hits fed to the panel) lists files from a whole
//! branch, filled in the background (`panel.branch_view`, `panel.feed_paths`).
//! Compare by content ([`compare`]) and synchronize dirs ([`sync`]) work over any [`Vfs`]; the
//! `compare.*` commands run them to the end, the GUI calls them with a cancellation token.
//! The connections of the tree are file systems too (`remote.rs`): `ftp://<connection>/<path>`
//! lists and stats through an FTP session opened on first use with the stored password.
//! Copy, move, delete and mkdir are jobs of the operations queue ([`Engine::ops`], `rc-ops`):
//! an `ops.*` command answers at once with the queued job, and the job's progress, questions
//! and end arrive as [`EngineEvent::Job`]. Transfers to and from servers resume after a lost
//! connection and a restart (`transfers.rs`, [`Engine::restore_transfers`]; RC-060-07).
//! The settings are a typed schema over the database ([`settings`]): `settings.get` and
//! `settings.set`, the latter refusing every MCP and vault key.
//! Multi-rename (`multi_rename.*`, [`MultiRenameRequest`]) previews a rule with `rc-rename`,
//! carries the steps out as a rename job of the same queue and keeps every run in the undo log
//! of the database (`rename_log`), from which `multi_rename.undo` reverses the latest one; its
//! presets and the rule last used are two settings values (`multi_rename.preset_*`).
//! Login scripts ([`login_script`], RC-050-08) live in the database; the `login_scripts.*`
//! commands edit them and [`Engine::login_script_secrets`] gives a run its secrets.
//! The [`Keymap`] is data of this crate too: a key chord names a [`Command`], so the window holds
//! no key logic of its own; the keys in force are the standard's with the person's deviations,
//! the setting `keys.overrides` (`keymap.list`, `keymap.set`; RC-100-21).
//! The drive bar's entries are the engine's too (`drives.rs`): drives asked off the UI thread with
//! a time limit, the WSL distributions and the saved servers; `panel.change_drive` returns a panel
//! to the directory it last showed on that drive.
//! An MCP call the policy asks about waits for the person in the window ([`Engine::ask_mcp`],
//! `mcp_questions.rs`); only the window answers, with the `GuiOnly` command `mcp.answer`.
//! Each panel has folder tabs with a folder history, and the directory hotlist keeps favourite
//! folders ([`tabs`], `hotlist.rs`; RC-010-03).
//! The command line under the panels ([`command_line`]) runs through `cmdline.run`: `cd` and a
//! drive move the panel, any other line starts in the system's shell; the quick search and the
//! quick filter (`panel.filter`) match names as [`quick_search`] says.
//! Archives open in a panel like folders (`archives.rs`): each is a read-only backend of its own,
//! `..` at its root leaves it, and `archive.test` reads every entry through the operations queue.
//! A file opened from inside one gets a read-only copy in a temporary folder ([`unpacked`]),
//! which the app removes at exit, or at a later start once its process has ended.
//! Properties, attributes and times, links, occupied space, `descript.ion` comments and names
//! for the clipboard are the `file.*` commands of RC-020-06 (`commands/properties.rs`); the size
//! column's folder counts run in the background per panel (`commands/dir_count.rs`).
//! FTPS certificates the system roots do not vouch for wait for a person too (`certs.rs`,
//! RC-070-02): the trusted ones live in the database, `certificates.answer` and
//! `certificates.remove` are the window's alone. Workspaces ([`workspaces`], RC-100-68) save what
//! both panels show under a name; column sets ([`columns`], RC-100-90) the file list's columns.

pub mod about;
mod api;
mod archives;
pub mod associations;
pub mod button_bars;
mod certs;
pub mod columns;
pub mod command_line;
mod commands;
mod comments;
pub mod compare;
mod connections;
pub mod device_transfer;
pub mod disk_usage;
mod dispatch;
mod drives;
mod error;
mod event;
pub mod exchange;
pub mod file_filter;
pub mod file_url;
mod flat;
pub mod forwards;
pub mod git;
mod hostkeys;
mod hotlist;
pub mod ignore_list;
pub mod import;
pub mod inventory;
mod keymap;
mod login_scripts;
mod mask;
mod mcp_questions;
mod plugin_admin;
pub mod plugin_connections;
pub mod plugins;
mod properties;
mod question_desk;
pub mod quick_search;
mod read_guard;
mod recover;
mod reexports;
mod registry;
mod remote;
mod remote_edit;
mod scans;
pub mod search;
pub mod secret_sources;
mod secrets;
mod session_lock;
mod sessions;
pub mod settings;
mod sort;
mod state;
mod stored_rows;
pub mod sync;
mod system_unlock;
pub mod tabs;
#[cfg(test)]
mod test_support;
mod text;
mod transfers;
pub mod tree;
pub mod unpacked;
mod unrar;
mod updates;
pub mod user_commands;
pub mod viewer;
mod watch;
pub mod workspaces;
mod zone;

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    time::Duration,
};

use rc_db::Db;
use rc_ops::{Backend, EventSink, Queue, QueueConfig, SystemTrash};
use rc_vault::Vault;
use rc_vfs::{IoCancel, LocalFs, TimeoutFs, Timeouts, Vfs, WslCatalog};
use tokio::sync::broadcast;

use crate::recover::LockOrRecover as _;

pub use api::*;
pub use reexports::*;

/// How many events a slow subscriber may fall behind before it misses some
/// ([`broadcast::error::RecvError::Lagged`]); it then re-reads the state it cares about.
const EVENT_BUFFER: usize = 256;

/// The rows of a page until a window reports its own ([`Engine::set_page_rows`]).
const DEFAULT_PAGE_ROWS: usize = 20;

/// This machine's drives, each call held to the default time limits: a share that does not
/// answer never holds its caller.
fn local_fs() -> TimeoutFs {
    TimeoutFs::new(Arc::new(LocalFs::new()), Timeouts::default())
}

/// The core. Clones share everything.
#[derive(Clone)]
pub struct Engine {
    inner: Arc<Inner>,
}

struct Inner {
    /// This machine's drives as the panels, the dialogs and MCP see them: every call within its
    /// time limit, stopped by `io_cancel` (RC-080-04).
    local: Arc<dyn Vfs>,
    /// Stops the calls on `local` that wait (`panel.cancel_io`); the queue's copies have their
    /// own time limits and their own cancel.
    io_cancel: IoCancel,
    /// The operations queue: copy, move, delete, mkdir.
    ops: Queue,
    state: Mutex<State>,
    /// The terminal sessions, by id; apart from `state` so a terminal never waits on a panel.
    terminals: Mutex<BTreeMap<TermId, commands::terminal::Terminal>>,
    events: broadcast::Sender<EngineEvent>,
    /// The WSL distributions, read on first use.
    wsl: WslCatalog,
    /// The vault of the engine's database, once attached ([`Engine::attach_vault`]).
    vault: OnceLock<Vault>,
    system_unlock: system_unlock::SystemUnlock,
    /// The database, attached once ([`Engine::attach_db`]).
    db: OnceLock<Db>,
    /// The host-key questions waiting for a person.
    host_keys: hostkeys::HostKeyDesk,
    /// Where `agent.list_identities` looks when fixed ([`Engine::attach_agent_sources`]).
    agent_sources: OnceLock<Vec<AgentSource>>,
    /// The fingerprints (never values) of the secrets seen, for [`Engine::scrub_secrets`]; shared
    /// with the snapshots [`Engine::secret_scrubber`] hands out, copied when one is remembered.
    known_secrets: Mutex<Arc<secrets::Fingerprints>>,
    /// Serializes storing a secret and removing the vault, so no secret lands in a removed one,
    /// and every write that makes a connection hold a secret with MCP's endpoint check.
    secret_writes: tokio::sync::Mutex<()>,
    /// Serializes reading the stored speed limit with handing it to `ops`.
    speed_limit_turn: tokio::sync::Mutex<()>,
    /// The drives and what they answered.
    drives: drives::DriveCatalog,
    /// The judge MCP dispatches run under ([`Engine::attach_read_judge`]).
    read_judge: OnceLock<ReadJudge>,
    /// The judge of what an MCP call's jobs write ([`Engine::attach_write_judge`]).
    write_judge: Arc<OnceLock<read_guard::WriteJudge>>,
    /// The guard of the multi-renames of MCP calls ([`Engine::attach_rename_guard`]).
    rename_guard: Arc<OnceLock<Arc<dyn RenameGuard>>>,
    /// Taken while a multi-rename apply or undo starts its job (`multi_rename.rs`).
    rename_claim: std::sync::atomic::AtomicBool,
    /// The passwords typed for one shell (`secrets.provide_password`, RC-120-76).
    typed_passwords: commands::login_password::TypedPasswords,
    /// The SSH sessions, one per connection.
    sessions: sessions::SessionPool,
    /// The open sessions of remote connections (FTP), by backend.
    remotes: remote::Remotes,
    /// The MCP calls waiting for the person in the window (RC-010-13).
    mcp_questions: mcp_questions::McpDesk,
    /// The questions of file-system plugins waiting for the person (RC-120-41).
    plugin_asks: plugins::PluginAskDesk,
    /// The archives open as backends (RC-030-02).
    archives: archives::ArchiveCatalog,
    /// The FTPS certificate questions waiting for a person (RC-070-02).
    certificates: certs::CertificateDesk,
    /// The plugin folder, its execution log and the plugins' health (RC-100-09).
    plugins: OnceLock<plugin_admin::PluginDesk>,
    /// The walks of `files.search` waiting for their next page (RC-080-50).
    search_pages: Mutex<commands::search::SearchPages>,
    /// The results of `files.find_duplicates` waiting for their next page (RC-100-98).
    duplicate_pages: Mutex<commands::duplicates::DuplicatePages>,
    /// The self-update: its state, the download, the hand-over (RC-100-05 ... RC-100-07).
    updates: updates::UpdateDesk,
    /// The workspace applied last and the turn of an apply (RC-100-68).
    workspaces: workspaces::WorkspaceDesk,
    /// The folder trees' levels, read lazily and bounded (RC-100-88, `tree.rs`).
    tree: tree::TreeStore,
    /// The panels' git runs (RC-100-97, `git/follow.rs`).
    git: git::GitDesk,
    /// The columns content plugins fill (RC-120-42, `columns/content.rs`).
    content: columns::ContentDesk,
    /// The trees of the file-system plugins (RC-120-41, `plugins/filesystem/desk.rs`).
    trees: plugins::TreeDesk,
    /// The panels' file watcher (RC-110-02, `watch.rs`).
    watch: watch::WatchDesk,
    /// The server files edited through watched copies (RC-110-01).
    remote_edits: remote_edit::RemoteEdits,
    /// The virus check: which scanner is asked, and what a person's trial of it showed.
    scans: scans::ScanDesk,
}

struct State {
    left: PanelState,
    right: PanelState,
    active: PanelId,
    /// Rows per page of each panel, by [`PanelId::index`].
    page_rows: [usize; 2],
    /// Tiles per line of each panel's thumbnails, by [`PanelId::index`] (RC-100-89).
    page_tiles: [usize; 2],
    /// Whether the panels list hidden and system entries (`panel.toggle_hidden`).
    show_hidden: bool,
    /// The directory each panel last showed on each drive, by [`PanelId::index`] and drive id.
    last_dirs: [commands::leave_drive::LastDirs; 2],
    /// The directory either panel last showed on each drive: where an open connection's button
    /// returns (RC-110-38).
    last_shown: BTreeMap<String, VfsPath>,
    /// The terminal session each panel shows in its terminal view, by [`PanelId::index`]; kept
    /// while the panel shows its files, so the toggle returns to the same shell.
    shown: [Option<TermId>; 2],
    /// Both panels' tabs; the panel's own state is its active tab's.
    tabs: tabs::Tabs,
    /// The running folder counts of each panel's size column.
    counting: commands::dir_count::Counting,
}

impl Engine {
    /// An engine whose panels show `left` and `right`, the left one active.
    ///
    /// # Errors
    ///
    /// Either directory cannot be listed.
    pub async fn open(left: VfsPath, right: VfsPath) -> Result<Self, EngineError> {
        Self::open_with(left, right, drives::system(), DETAIL_TIMEOUT).await
    }

    /// [`Engine::open`] over the drives of `source`, which may take `timeout` to answer.
    pub(crate) async fn open_with(
        left: VfsPath,
        right: VfsPath,
        source: Arc<dyn drives::DriveSource>,
        timeout: Duration,
    ) -> Result<Self, EngineError> {
        let io_cancel = IoCancel::new();
        let local: Arc<dyn Vfs> = Arc::new(local_fs().with_cancel(io_cancel.clone()));
        let left = PanelState::load(&local, left).await?;
        let right = PanelState::load(&local, right).await?;
        let tabs = tabs::Tabs::new(&left, &right);
        let (events, _) = broadcast::channel(EVENT_BUFFER);
        let sink: EventSink = {
            let events = events.clone();
            // No subscriber is not an error: a headless engine may have none.
            Arc::new(move |event: rc_ops::JobEvent| {
                let _ = events.send(EngineEvent::Job {
                    job: event.job,
                    change: event.change,
                });
            })
        };
        let ops = Queue::new(QueueConfig::default(), sink);
        let drives = drives::DriveCatalog::new(source, timeout, events.clone());
        ops.register(
            BackendId::Local,
            Backend::new(Arc::new(local_fs())).with_trash(SystemTrash::for_this_platform()),
        );
        let engine = Self {
            inner: Arc::new(Inner {
                local,
                io_cancel,
                ops,
                state: Mutex::new(State {
                    left,
                    right,
                    active: PanelId::Left,
                    page_rows: [DEFAULT_PAGE_ROWS; 2],
                    page_tiles: [1; 2],
                    show_hidden: false,
                    last_dirs: Default::default(),
                    last_shown: BTreeMap::new(),
                    shown: [None; 2],
                    tabs,
                    counting: Default::default(),
                }),
                terminals: Mutex::new(BTreeMap::new()),
                events,
                wsl: WslCatalog::new(),
                vault: OnceLock::new(),
                system_unlock: Default::default(),
                db: OnceLock::new(),
                host_keys: hostkeys::HostKeyDesk::default(),
                agent_sources: OnceLock::new(),
                known_secrets: Mutex::new(Arc::default()),
                secret_writes: tokio::sync::Mutex::new(()),
                speed_limit_turn: tokio::sync::Mutex::new(()),
                drives,
                read_judge: OnceLock::new(),
                write_judge: Arc::default(),
                rename_guard: Arc::default(),
                rename_claim: std::sync::atomic::AtomicBool::new(false),
                typed_passwords: commands::login_password::TypedPasswords::default(),
                sessions: sessions::SessionPool::default(),
                remotes: remote::Remotes::default(),
                mcp_questions: mcp_questions::McpDesk::default(),
                plugin_asks: plugins::PluginAskDesk::default(),
                archives: archives::ArchiveCatalog::default(),
                certificates: certs::CertificateDesk::default(),
                plugins: OnceLock::new(),
                search_pages: Mutex::default(),
                duplicate_pages: Mutex::default(),
                updates: updates::UpdateDesk::default(),
                workspaces: workspaces::WorkspaceDesk::default(),
                tree: tree::TreeStore::default(),
                git: git::GitDesk::default(),
                content: columns::ContentDesk::default(),
                trees: plugins::TreeDesk::default(),
                watch: watch::WatchDesk::default(),
                remote_edits: remote_edit::RemoteEdits::default(),
                scans: scans::ScanDesk::default(),
            }),
        };
        engine.install_transfer_hooks();
        Ok(engine)
    }

    /// An engine for a run without a window: both panels on `start`.
    ///
    /// # Errors
    ///
    /// `start` cannot be listed.
    pub async fn headless(start: VfsPath) -> Result<Self, EngineError> {
        Self::open(start.clone(), start).await
    }

    /// Gives the engine its database; the trust store and later the connections live there.
    /// Answers `false` when one was attached already (the first one stays).
    pub fn attach_db(&self, db: Db) -> bool {
        self.inner.db.set(db).is_ok()
    }

    /// The attached database.
    pub(crate) fn db(&self) -> Result<&Db, EngineError> {
        self.inner.db.get().ok_or(EngineError::DatabaseUnavailable)
    }

    /// A receiver of every change from now on.
    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<EngineEvent> {
        self.inner.events.subscribe()
    }

    /// The operations queue, where backends are registered and jobs can be awaited.
    #[must_use]
    pub fn ops(&self) -> &Queue {
        &self.inner.ops
    }

    /// The panel keyboard input goes to.
    #[must_use]
    pub fn active_panel(&self) -> PanelId {
        self.state().active
    }

    /// How many rows of `panel` fit in the window, what `panel.move_cursor` pages by. A layout
    /// fact the window reports, not a user action: no command, no event.
    pub fn set_page_rows(&self, panel: PanelId, rows: usize) {
        self.state().page_rows[panel.index()] = rows.max(1);
    }

    /// The backend of `path`.
    fn vfs(&self, path: &VfsPath) -> Result<Arc<dyn Vfs>, EngineError> {
        // A tab's connection nobody opened since the start stays closed (RC-130-14).
        self.refuse_asleep(path)?;
        match path.backend {
            BackendId::Local => Ok(Arc::clone(&self.inner.local)),
            BackendId::Archive { .. } => Ok(self.archive_fs(&path.backend)?),
            // The one that asks nobody; `Engine::attended` is the window's.
            BackendId::Plugin { .. } => self.tree_vfs(path),
            // A remote backend once it is open (`Engine::open_vfs` opens one); a quick
            // connection's never for an MCP call.
            _ => {
                if let BackendId::Sftp { connection_id, .. } = path.backend {
                    self.quick_for_call(ConnectionId(connection_id))?;
                }
                let open = self.inner.remotes.open().get(&path.backend).cloned();
                let open = open.ok_or(EngineError::BackendUnavailable)?;
                self.root_for_call(&path.backend)?;
                Ok(open)
            }
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.inner.state.lock_or_recover("engine.state")
    }

    fn resolve(&self, panel: Option<PanelId>) -> PanelId {
        panel.unwrap_or_else(|| self.active_panel())
    }

    /// The directory of panel `id` and the entry under its cursor: where a command that takes
    /// "the path given, else the entry under the cursor" starts.
    fn place_and_cursor(&self, id: PanelId) -> (rc_vfs::VfsPath, Option<rc_vfs::Entry>) {
        let state = self.state();
        let panel = state.panel(id);
        (panel.path.clone(), panel.cursor_entry().cloned())
    }

    fn snapshot(&self, panel: Option<PanelId>) -> PanelSnapshot {
        let state = self.state();
        let id = panel.unwrap_or(state.active);
        state.panel(id).snapshot(id, id == state.active)
    }

    fn publish(&self, event: EngineEvent) {
        // A folder shown anew asks for its git marks (RC-100-97).
        if let EngineEvent::Panel {
            panel,
            change: PanelChange::Navigated,
        } = event
        {
            self.git_follow(panel);
        }
        // The packers built from the packages as they were are let go (RC-120-40).
        if matches!(event, EngineEvent::PluginsChanged) {
            self.inner.archives.packers.forget();
        }
        // So is what content plugins read for the columns (RC-120-42).
        self.content_notes(&event);
        // The trees come and go with their plugins (RC-120-41).
        self.tree_notes(&event);
        // And what a plugin asks is over (RC-120-41).
        self.plugin_ask_notes(&event);
        // No subscriber is not an error: a headless engine may have none.
        let _ = self.inner.events.send(event);
    }
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
