//! The `rcommander` binary: the window without a subcommand - two panels over `rc-engine`, with
//! the MCP server on 127.0.0.1 inside it - the MCP server over stdio with `mcp`, a backup of the
//! database with `backup <target>`, the plugin author's tools with `plugin ...`, and with one or two
//! paths (`rcommander <folder or file> [<folder or file>]`) the window showing them.

// A GUI program on Windows: no console window opens behind it. The price is that `--version`
// and `--help` print nothing when started from a console (it has none attached); `backup`
// and `plugin` attach to their caller's console (`console.rs`).
#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod backup_cli;
mod console;
mod format;
mod gpu_loss;
mod i18n;
mod keymap;
mod locale;
mod mcp;
#[cfg(windows)]
mod native_window;
mod platform;
mod plugin_cli;
mod portable;
mod recover;
mod term;
mod theme;
mod update_cli;

use std::{path::PathBuf, process::ExitCode};

use clap::{Parser, Subcommand};

/// The version line of `--version`: the package version, the commit and the build time that
/// `build.rs` compiled in.
const LONG_VERSION: &str = concat!(
    env!("CARGO_PKG_VERSION"),
    " (",
    env!("RC_BUILD_COMMIT"),
    ", built ",
    env!("RC_BUILD_TIME"),
    ")"
);

#[derive(Parser)]
#[command(name = "rcommander", version, long_version = LONG_VERSION, about)]
#[command(args_conflicts_with_subcommands = true)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    /// A folder to show, or a file to select in its folder: one path goes to the active panel, two
    /// to the left and the right panel (a `file://` address works). A path named like a subcommand
    /// or `help` is written `./mcp`, or after `--`.
    paths: Vec<std::ffi::OsString>,
    // The hidden `--screenshots` run (RC-100-45).
    #[command(flatten)]
    shots: app::screenshots::Flags,
}

#[derive(Subcommand)]
enum Command {
    /// Serve rCommander's tools over MCP on stdin/stdout.
    Mcp,
    /// Back up the database to a file, or to a folder under a generated name; works while the
    /// window runs. Exits with 0 only for a backup that passed its integrity check.
    Backup {
        /// The backup file, or a folder for rcommander-YYYYMMDD-HHMMSS.db.
        target: PathBuf,
        /// Replace the file if it exists.
        #[arg(long)]
        overwrite: bool,
    },
    /// Write, package, sign, verify and check plugins (new, package, verify, conformance,
    /// keygen).
    Plugin {
        #[command(subcommand)]
        command: plugin_cli::PluginCommand,
    },
    /// The updater the window starts from a copy of itself (RC-100-06); hidden.
    #[command(hide = true)]
    ApplyUpdate {
        #[arg(long)]
        journal: PathBuf,
    },
    /// How the update check takes this installation (RC-100-52), for the package channels' CI;
    /// hidden.
    #[command(hide = true)]
    InstallKind,
}

/// `args` without the process serial number (`-psn_0_12345`) older macOS versions pass when the
/// system starts an app: only as the one argument of the launch, so `-- -psn_x` and a
/// subcommand's own arguments are never touched.
fn without_serial_number(args: Vec<std::ffi::OsString>, macos: bool) -> Vec<std::ffi::OsString> {
    let launched = args.len() == 2 && args[1].to_string_lossy().starts_with("-psn_");
    if macos && launched {
        args.into_iter().take(1).collect()
    } else {
        args
    }
}

fn main() -> ExitCode {
    // Before anything loads a library by its name (RC-120-81).
    #[cfg(windows)]
    platform::dll_search::leave_out_working_directory();
    // The About page and `app.about` name the build, in the window and over `rcommander mcp`.
    rc_engine::about::stamp_build(env!("RC_BUILD_COMMIT"), env!("RC_BUILD_TIME"));
    let cli = Cli::parse_from(without_serial_number(
        std::env::args_os().collect(),
        cfg!(target_os = "macos"),
    ));
    // Where this process keeps its data - the profile, or `data` beside a portable copy
    // (RC-100-95) - before the update's recovery and before anything opens the database.
    portable::choose();
    if let Some(code) = app::screenshots::run_if_asked(&cli.shots) {
        return code;
    }
    match cli.command {
        // An update the last run left half done ends before the window and its database open.
        None if update_cli::recover_before_window() => ExitCode::SUCCESS,
        None => match app::run(cli.paths) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("rcommander: {error}");
                ExitCode::FAILURE
            }
        },
        Some(Command::Backup { target, overwrite }) => backup_cli::run(&target, overwrite),
        Some(Command::Plugin { command }) => plugin_cli::run(command),
        Some(Command::ApplyUpdate { journal }) => update_cli::apply(&journal),
        Some(Command::InstallKind) => update_cli::print_install_kind(),
        Some(Command::Mcp) => {
            let served = match tokio::runtime::Runtime::new() {
                Ok(runtime) => runtime
                    .block_on(rc_mcp::run_stdio())
                    .map_err(|error| format!("{error:#}")),
                Err(error) => Err(error.to_string()),
            };
            // A headless engine's copies of files opened from archives.
            rc_engine::unpacked::remove_own();
            match served {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("rcommander mcp: {error}");
                    ExitCode::FAILURE
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "cli_tests.rs"]
mod cli_tests;
