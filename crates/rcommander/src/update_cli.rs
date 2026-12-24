//! The self-update's process half (RC-100-06): the hidden `rcommander apply-update --journal
//! <path>` the window starts from a copy of itself in `<data>/update/updater/`, and what a start
//! does with an update before it opens the database.
//!
//! `apply-update` is `rc_update::install::apply::run`: it waits for the window to end, switches
//! the files, starts the new version and waits for its proof in the journal, or takes the switch
//! back. Its output goes to `<data>/update/updater.log` (the window started it so); it opens no
//! window and no console.
//!
//! `install-kind` (hidden, RC-100-52) prints what the update check takes this installation for -
//! `portable`, `scoop`, `homebrew`, `winget`, `deb`, `rpm` or `unknown` - and on a second line
//! the package manager's command, if one updates it: what the package channels' CI checks after
//! installing through a manager (`package-channels.yml`, `packages-repo.yml`).

use std::path::Path;
use std::process::ExitCode;
use std::sync::Mutex;

use rc_update::install::InstanceLock;
use rc_update::install::recover::{Recovery, database_is_aside, recover_at_start};

use crate::recover::LockOrRecover as _;

/// This start's share of the instance lock, taken before the database opens - by a start that
/// still has to prove an update (RC-120-91) in [`recover_before_window`], by every other one in
/// `app/startup/restore.rs` (RC-130-24) - and freed by the system with the process. The share of
/// the window's updates follows in `Engine::start_updates`.
static START_SHARE: Mutex<Option<InstanceLock>> = Mutex::new(None);

/// Hands this start's share out: a restore needs the lock alone, this process's share included.
pub fn take_start_share() -> Option<InstanceLock> {
    START_SHARE.lock_or_recover("start_share").take()
}

/// Keeps this start's share until the process ends.
pub fn keep_start_share(share: Option<InstanceLock>) {
    *START_SHARE.lock_or_recover("start_share") = share;
}

/// `rcommander apply-update --journal <path>`.
pub fn apply(journal: &Path) -> ExitCode {
    let _ = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .try_init();
    let free_space = |folder: &Path| rc_vfs::disk_space(folder).ok().map(|(free, _)| free);
    match rc_update::install::apply::run(journal, &free_space) {
        Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
        Err(error) => {
            eprintln!("rcommander apply-update: {error:#}");
            ExitCode::FAILURE
        }
    }
}

/// Before the window opens and its database: ends or continues an update the journal records.
/// `true` when this process must end: it started the restored previous program in its place, or
/// the database is set aside and opening it would create an empty one.
pub fn recover_before_window() -> bool {
    let Some(data) = rc_db::Db::default_path()
        .ok()
        .and_then(|database| database.parent().map(Path::to_path_buf))
    else {
        return false;
    };
    let Ok(executable) = std::env::current_exe() else {
        return false;
    };
    let mut instance = None;
    let recovered = recover_at_start(&data, &executable, env!("CARGO_PKG_VERSION"), &mut instance);
    keep_start_share(instance);
    match recovered {
        Ok(Recovery::Continue) => ends_without_database(&data),
        Ok(Recovery::Restart(program)) => {
            // console-window: allow (rcommander is a GUI program and opens no console of its own)
            let started = std::process::Command::new(&program)
                .args(rc_update::install::process::switches(
                    std::env::args_os().skip(1),
                ))
                .spawn();
            match started {
                Ok(_) => true,
                Err(error) => {
                    eprintln!("rcommander: the previous version did not start: {error}");
                    false
                }
            }
        }
        Err(error) => {
            // The program folder may hold two versions: the manual recovery of
            // docs/development.md, "Taking an update back by hand".
            eprintln!("rcommander: the last update could not be taken back: {error:#}");
            ends_without_database(&data)
        }
    }
}

/// Whether the database is set aside by a roll-back; says so.
fn ends_without_database(data: &Path) -> bool {
    let aside = database_is_aside(data);
    if aside {
        eprintln!(
            "rcommander: the database is set aside while an update is taken back; start again in \
             a moment"
        );
    }
    aside
}

/// `rcommander install-kind`.
pub fn print_install_kind() -> ExitCode {
    crate::console::attach_parent();
    let Ok(executable) = std::env::current_exe() else {
        eprintln!("rcommander install-kind: the running program cannot be located");
        return ExitCode::FAILURE;
    };
    let found = rc_update::install_kind::detect(&executable);
    println!("{}", found.kind.as_str());
    if let Some(command) = found.kind.update_command() {
        println!("{command}");
    }
    ExitCode::SUCCESS
}
