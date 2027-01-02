//! Starting the window: the database, the engine on the start folders, the MCP server inside
//! the app, the stored window geometry and theme - then iced, as a daemon whose first window is
//! the main window and whose others are dialogs in windows of their own (RC-080-15).
//!
//! The engine and the MCP server live on a tokio runtime of their own that outlasts the window,
//! so the server keeps answering while iced owns the main thread; it stops after the window
//! closes, and its instance file goes with it. The way out is bounded (`exit.rs`, RC-080-58).

use std::{
    error::Error,
    path::Path,
    sync::{Arc, Mutex},
};

use iced::{Task, system, window};
use rc_db::Db;
use rc_engine::{
    Engine, EngineError, Keymap, VfsPath,
    settings::{
        LANGUAGE_KEY, MACOS_CMD_AS_CTRL_KEY, MACOS_LOOK_KEY, THEME_KEY, stored_bool, stored_setting,
    },
};
use rc_vault::Vault;

use super::{
    App, Message,
    dialog_windows::{self, DialogWindow, DialogWindows},
    drive_bar::{self, DriveBarLayout},
    window_state::{self, Geometry, WindowState},
};
use crate::{
    i18n::{error_text, t},
    mcp::{self, McpServer, McpStatus},
    theme::{self, ThemeChoice},
};

mod exit;
mod folder;
pub mod opened;
mod restore;

pub(super) use exit::{QUIT_LIMIT, leave, within};
use restore::Restored;

/// What the window starts with; cloned into iced's start function.
#[derive(Clone)]
struct Setup {
    engine: Engine,
    db: Option<Db>,
    geometry: Geometry,
    drive_layout: DriveBarLayout,
    mcp: McpStatus,
    server: McpServer,
    theme: ThemeChoice,
    /// The keymap in force: the standard with the person's deviations (RC-100-21).
    keymap: Keymap,
    notice: Option<String>,
    /// The kept masks of Num+ and Num-.
    masks: Vec<String>,
    info: Option<String>,
    /// Where each dialog window was left.
    dialogs: Vec<(DialogWindow, Geometry)>,
    /// The workspace `workspaces.on_start` applies once the window runs (RC-100-68).
    workspace: Option<rc_engine::WorkspaceId>,
}

/// Opens the window and runs until it closes.
///
/// # Errors
///
/// No runtime starts, no start directory can be listed, or the window cannot open.
pub fn run(args: Vec<std::ffi::OsString>) -> Result<(), Box<dyn Error>> {
    opened::remember(args);
    let runtime = tokio::runtime::Runtime::new()?;
    // The copies of files opened from archives by runs that have ended (RC-030-02).
    runtime.spawn_blocking(rc_engine::unpacked::remove_stale);
    let setup = match runtime.block_on(prepare()) {
        Ok(setup) => setup,
        Err(error) => {
            // A start that fails ends without a word on screen: its reason into the error log.
            tracing::error!(code = error.code(), %error, "the window did not start");
            exit::let_log_settle(runtime.handle());
            return Err(error.into());
        }
    };
    // The error log is there now.
    #[cfg(windows)]
    crate::platform::dll_search::report();
    let server = Arc::clone(&setup.server);
    exit::prepare(runtime.handle().clone(), Arc::clone(&server));
    let shown = iced::daemon(
        move || App::boot(setup.clone()),
        App::update,
        App::window_root,
    )
    .title(App::title)
    .theme(App::theme)
    // Windows' text size (RC-110-79).
    .scale_factor(App::scale_factor)
    .subscription(App::subscription)
    .default_font(theme::UI_FONT)
    // The buttons' icons (RC-080-07) and the symbol collection (RC-110-10), compiled in.
    .font(theme::icon::FONT_BYTES)
    .font(theme::symbols::FONT_BYTES)
    .font(rcubes::icon::FONT)
    .run();
    tracing::debug!("iced ended");
    // A window that never opened (a second start among them, RC-100-67) ends without a word on
    // screen: its reason goes into the error log.
    if let Err(error) = &shown {
        tracing::error!(%error, "the window did not open");
        exit::let_log_settle(runtime.handle());
    }
    if !exit::claim() {
        exit::wait_for_guard();
    }
    exit::finish(runtime.handle(), &server);
    tracing::debug!(limit = ?exit::RUNTIME_LIMIT, "the app's runtime stops");
    runtime.shutdown_timeout(exit::RUNTIME_LIMIT);
    shown?;
    tracing::debug!("the process ends");
    // Nothing is left to store; no drop may hold the process (RC-080-58).
    std::process::exit(0)
}

/// The database, the engine and the MCP server, before the window opens.
async fn prepare() -> Result<Setup, EngineError> {
    let mut notice = None;
    let mut info = None;
    let mut workspace = None;
    // A restore staged in the last run is swapped in before anything opens the file - only the
    // one whose digest the window's restore stored in the database and that passes its check
    // again (RC-080-09); another file of that name is set aside, and the notice says so. While
    // another window or a headless server has the database open, it waits (RC-130-24).
    let (restored, refused) = restore::at_start().await;
    let opened = if refused { None } else { Some(open_db().await) };
    let db = match opened {
        Some(Ok(db)) => Some(db),
        failed => {
            notice = Some(match failed {
                Some(Err(rc_db::DbError::Newer { .. })) => t!("status.db_newer").to_owned(),
                Some(Err(error)) => t!("status.db_unavailable", error = error),
                _ => t!("status.db_restoring").to_owned(),
            });
            // A private database keeps the MCP server running; nothing of it is kept.
            Db::open_in_memory().await.ok()
        }
    };
    // The language of this run, before the window's first text (RC-100-47).
    if let Some(db) = &db {
        choose_language(db).await;
    }
    match &restored {
        Restored::Applied => info = Some(t!("db.restore_applied").to_owned()),
        Restored::Waiting => notice = notice.or_else(|| Some(t!("db.restore_waiting").to_owned())),
        Restored::Failed(error) => notice = notice.or_else(|| Some(error_text(error.code()))),
        Restored::Nothing => {}
    }
    if let Some(db) = &db {
        // Warn and error lines into the error log, the console on stderr; the watch for a lost
        // graphics device beside them.
        rc_db::install_diagnostics_with(db, crate::gpu_loss::layer());
        // After the error log is there: a failure leaves its line.
        restore::remove_previous(db, &restored);
    }
    // A portable marker this start passed over (RC-100-95): the data stays in the profile.
    if let Some(code) = crate::portable::refusal() {
        tracing::warn!(
            code,
            "the portable marker beside the program was passed over"
        );
        notice = notice.or_else(|| Some(t!("status.portable_ignored", reason = error_text(code))));
    }
    // The Mac's look and its Cmd key (RC-100-49), before the first text and the first key; then
    // the accent colour, found off the UI thread.
    let (mac_look, cmd_as_ctrl) = match &db {
        Some(db) => (
            stored_bool(db, MACOS_LOOK_KEY).await,
            stored_bool(db, MACOS_CMD_AS_CTRL_KEY).await,
        ),
        None => (true, true),
    };
    crate::keymap::set_cmd_as_ctrl(cmd_as_ctrl);
    theme::init(mac_look);
    // The colour themes before the window opens, so its first frame has them (RC-100-50).
    if let Some(db) = &db {
        let read = super::settings::read_themes(db.clone()).await;
        theme::themes::set_state(&read.state);
        theme::themes::set_assigned(read.connections);
        theme::colour_rules::set_rules(&read.rules);
    }
    // The engine opens at home; the panels move to the tabs of the last run or their start
    // folders once those answered, looked at side by side (RC-110-64).
    let home = folder::start_directory();
    let engine =
        match Engine::open(VfsPath::local(home.clone()), VfsPath::local(home.clone())).await {
            Ok(engine) => engine,
            Err(error) => {
                tracing::warn!(
                    code = error.code(),
                    "the home folder does not open; both panels start at the root"
                );
                Engine::headless(VfsPath::local(folder::root_directory())).await?
            }
        };
    // The tabs of the last run (RC-010-03), unless a start folder is forced; then the workspace
    // to start with, if one is set (RC-100-68).
    let restore_tabs = db.is_some() && std::env::var_os("RC_START_DIR").is_none();
    if let Some(db) = &db {
        engine.attach_db(db.clone());
        // The hidden-files switch of the last run, before the panels are listed again.
        engine.restore_settings().await;
        // Before the tabs are looked for: one may lie on a plugin's drive (RC-130-14).
        if let Some(data_dir) = db.path().and_then(Path::parent) {
            folder::ready_plugins(&engine, data_dir).await;
        }
    }
    let placed = folder::place_panels(&engine, db.as_ref(), &home, restore_tabs).await;
    if let Some(silent) = &placed.silent {
        info = info.or_else(|| {
            Some(t!(
                "status.start_folder_silent",
                folder = silent.display(),
                home = home.display()
            ))
        });
    }
    info = info.or(super::tabs::relocated_note(&placed.relocated));
    if let Some(db) = &db {
        if restore_tabs {
            workspace = engine.start_workspace().await;
        }
        // The transfers the last run left in the middle, back in the queue, paused (RC-060-07).
        match engine.restore_transfers().await {
            Ok(restored) if !restored.is_empty() => {
                info = info.or_else(|| Some(t!("queue.restored", count = restored.len())));
            }
            Ok(_) => {}
            Err(error) => {
                tracing::warn!(
                    code = error.code(),
                    "the last run's transfers were not restored"
                );
            }
        }
        // The server copies the last run kept with a change, each asked about (RC-110-01).
        let kept = engine.restore_remote_edits().await;
        if kept.offered > 0 {
            tracing::info!(
                kept = kept.offered,
                "server copies kept at the last quit are offered"
            );
        }
        if let Some(aside) = kept.aside {
            info = Some(t!("remote_edit.kept_aside", folder = aside.display()));
        }
        // The saved transfer lists marked "restore at start", loaded and stopped (RC-010-15).
        match engine.restore_queue_lists().await {
            Ok(loaded) if !loaded.is_empty() => {
                info = info.or_else(|| Some(t!("queue.lists_restored", count = loaded.len())));
            }
            Ok(_) => {}
            Err(error) => tracing::warn!(code = error.code(), "the queue lists were not restored"),
        }
        match Vault::open(db.clone()).await {
            Ok(vault) => {
                engine.attach_vault(vault);
                // The window alone opens it through the system's keychain, when a person switched
                // that on (RC-130-104).
                engine
                    .attach_system_unlock(rc_engine::system_keychain())
                    .await;
            }
            // The app runs without its vault; stored secrets stay out of reach until a restart.
            Err(error) => notice = notice.or_else(|| Some(error_text(error.code()))),
        }
    }
    let geometry = match &db {
        Some(db) => window_state::load(db).await,
        None => None,
    };
    let masks = match &db {
        Some(db) => super::mru::MASKS.load(db).await,
        None => Vec::new(),
    };
    let drive_layout = match &db {
        Some(db) => drive_bar::load_layout(db).await,
        None => DriveBarLayout::default(),
    };
    let dialogs = match &db {
        Some(db) => dialog_windows::load(db).await,
        None => Vec::new(),
    };
    // The window answers the MCP calls that ask; from before the server starts (RC-010-13).
    engine.attach_window();
    // The panels' file watcher, after the settings it reads are there (RC-110-02).
    engine.start_watching();
    let (server, mcp) = match &db {
        Some(db) => {
            let instance_file = rc_mcp::instance::default_path().ok();
            mcp::launch(engine.clone(), db.clone(), instance_file).await
        }
        None => (None, McpStatus::Off),
    };
    let theme = match &db {
        Some(db) => saved_theme(db).await,
        None => ThemeChoice::default(),
    };
    let (keymap, notice) = super::unheard::keymap(&engine, notice).await;
    Ok(Setup {
        keymap,
        engine,
        db,
        geometry: WindowState::new(geometry).geometry(),
        drive_layout,
        mcp,
        server: Arc::new(Mutex::new(server)),
        theme,
        notice,
        masks,
        info,
        dialogs,
        workspace,
    })
}

/// The language the setting names, taken for this run; `auto` leaves the desktop's.
async fn choose_language(db: &Db) {
    let value = stored_setting(db, LANGUAGE_KEY).await;
    crate::locale::choose_setting(value.as_ref().and_then(|v| v.as_str()).unwrap_or_default());
}

async fn saved_theme(db: &Db) -> ThemeChoice {
    let value = stored_setting(db, THEME_KEY).await;
    ThemeChoice::from_setting(value.as_ref().and_then(|v| v.as_str()).unwrap_or_default())
}

async fn open_db() -> rc_db::Result<Db> {
    Db::open(Db::default_path()?).await
}

impl App {
    fn boot(setup: Setup) -> (Self, Task<Message>) {
        let mut window = setup.geometry.window_settings();
        // The title bar's, Alt+Tab's and the taskbar's icon (RC-010-19).
        window.icon = super::settings::window_icon();
        // Its X asks first: the tabs and the places are stored before the app ends.
        window.exit_on_close_request = false;
        // macOS with the Mac's look: one surface from the top edge, the traffic lights over it,
        // as Finder's (`view.rs` keeps the title bar's height free); without it the system's
        // title bar (RC-100-49).
        #[cfg(target_os = "macos")]
        if theme::mac_look() {
            window.platform_specific.title_hidden = true;
            window.platform_specific.titlebar_transparent = true;
            window.platform_specific.fullsize_content_view = true;
        }
        let (main, opened) = window::open(window);
        let mut app = Self::new(setup.engine, setup.keymap);
        app.dialog_windows = DialogWindows::new(main, setup.dialogs);
        app.db = setup.db;
        app.window = WindowState::new(Some(setup.geometry));
        app.mcp = setup.mcp;
        app.mcp_server = setup.server;
        app.notice = setup.notice;
        app.mask_history = setup.masks;
        app.drive_bar.layout = setup.drive_layout;
        app.info = setup.info;
        app.mcp_questions = app.engine.mcp_questions();
        app.mcp_grants = app.engine.mcp_grants();
        // The server copies a last run kept with a change, offered now (RC-110-01).
        app.read_remote_edits();
        // `RC_THEME=dark|light` overrides the setting (screenshots of both looks).
        let choice = match std::env::var("RC_THEME").as_deref() {
            Ok("dark") => ThemeChoice::Dark,
            Ok("light") => ThemeChoice::Light,
            _ => setup.theme,
        };
        // The system's mode is asked for in any case: the dialog can switch to it later.
        let _ = app.set_theme(choice);
        // The file icons, and the thumbnails' settings, which start their loads (RC-100-89).
        let icons = Task::batch([app.load_icon_mode(), app.thumbnail_settings_task()]);
        let fkey_bar = app.file_ops_settings_task();
        let stripes = app.stripes_task();
        // What F10 does (RC-080-17).
        let f10 = app.f10_task();
        // Whether the queue opens in a window of its own (RC-010-14).
        let queue = app.queue_own_task();
        // Whether the large dialogs open in windows of their own (RC-080-15).
        let dialogs = app.dialog_windows_task();
        // The column widths and the panel divider (RC-010-20), the folder trees (RC-100-88).
        let widths = Task::batch([app.resize_task(), app.tree_settings_task(None)]);
        // Whether a plain click clears the marks (RC-010-02), whether a slow one renames
        // (RC-120-03).
        let clicks = Task::batch([app.click_clears_task(), app.click_renames_task()]);
        // Whether Enter checks a checksum file (RC-020-10).
        let checksum_enter = app.checksum_enter_task();
        // Whether the dialogs' access keys are always underlined (RC-080-16), and whether their
        // buttons show icons (RC-110-39).
        let access_keys = Task::batch([app.access_keys_task(), app.button_icons_task()]);
        // What Ctrl+wheel, Ctrl++ and Ctrl+- do in the viewer (RC-020-12).
        let text_zoom = app.text_zoom_task();
        // Whether a plugin document's text shows its colours (RC-100-10).
        let token_colors = app.token_colors_task();
        // Whether the viewer offers to follow a file that grows (RC-130-86).
        let follow = app.follow_allowed_task();
        // How long Quick View waits for the cursor on a server (RC-110-28).
        let quick_pause = app.quick_pause_task();
        // Which of the columns beside the panels stand (RC-120-39); the preview column reads
        // nothing before the first key or click.
        let columns = app.dock_task();
        // What the favorites column and the drive menu list besides the drives; the folders are
        // not looked up before a key or click.
        let favorites = app.favorites_task();
        // Whether tabs are dragged and the menus show their keys (RC-010-24).
        let tabs = app.tabs_settings_task();
        // How the terminals copy (RC-040-07), and whether they can be searched (RC-130-88).
        let terminal_copy = Task::batch([app.terminal_copy_task(), app.find_task()]);
        // The quick search's settings and the command line's history (RC-010-08).
        let cmdline = super::cmdline::load(app.db.clone());
        // The workspaces: the palette's rows, the menu, an active one's themes (RC-100-68);
        // the one to start with applied.
        let workspaces = app.workspaces_task();
        // The own commands and the Start menu: the palette's rows and the Start menu (RC-100-86).
        let user_commands = app.user_commands_task();
        // The internal associations the context menu offers (RC-100-91).
        let associations = app.associations_task();
        // Whether the virus check is switched on, and with it its entries (RC-130-64).
        let scan = app.scan_enabled_task();
        // The button bars and their settings (RC-100-87).
        let button_bar = app.button_bar_task();
        let start = setup
            .workspace
            .map(|id| app.apply_workspace_now(id))
            .unwrap_or_default()
            .into_iter()
            .map(|effect| app.perform(effect))
            .collect::<Vec<_>>();
        let start = Task::batch(start);
        // A folder or file the program was started with, shown once the workspace is applied.
        let start = match opened::start_task(app.engine.clone()) {
            Some(argument) => start.chain(argument),
            None => start,
        };
        // Once the main window is open: the taskbar button's relaunch, so a middle click starts
        // one more rCommander (RC-100-67), and whether the menu bar shows - the bar is attached
        // to the window then (RC-080-18).
        let opened = opened
            .discard()
            .chain(crate::platform::taskbar::join(main))
            .chain(app.menu_bar_task())
            // The viewer plugins, after the window, so the first F3 waits for nothing (RC-110-48);
            // beside them the terminal shells, whose WSL list may take seconds (RC-110-64).
            .chain(Task::batch([
                app.preload_viewers_task(),
                // The window's own drop target, for virtual files too (RC-130-97).
                super::drag::drops(),
                Task::future(crate::term::load_shells(app.engine.clone())).discard(),
            ]));
        (
            app,
            Task::batch([
                opened,
                system::theme().map(Message::SystemTheme),
                icons,
                fkey_bar,
                stripes,
                f10,
                queue,
                dialogs,
                widths,
                clicks,
                checksum_enter,
                access_keys,
                text_zoom,
                token_colors,
                follow,
                quick_pause,
                columns,
                favorites,
                tabs,
                terminal_copy,
                cmdline,
                workspaces,
                user_commands,
                associations,
                scan,
                button_bar,
                start,
            ]),
        )
    }
}

// The website's and the wiki's screenshots start the window through `App::boot` with a setup of
// their own (RC-100-45).
#[path = "../screenshots/mod.rs"]
pub(crate) mod screenshots;
