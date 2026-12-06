//! UnRAR as a process of its own (RC-120-08): its fixed arguments, a child that is killed when it
//! is dropped or when the reader of its entry goes away, and what its exit code means.
//!
//! The switches, as UnRAR's manual (`rar.txt`, "Switches") documents them, UnRAR 5.0 or later:
//! `lt` lists technically, `p` prints an entry to standard output; `-v` lists every volume of a
//! volume set; `-c-` leaves out the archive comment (it could pose as entries); `-cfg-` ignores
//! the configuration file and the `RAR` variable; `-p-` asks for no password; `-y` answers every
//! question with yes; `-@` reads no file list from a name beginning with `@`; `-scf` prints the
//! listing as UTF-8 also into a pipe on Windows; `-inul` prints no message into an entry's
//! bytes; `--` ends the switches, so the archive and the entry are never read as one.

#[cfg(test)]
use std::ffi::OsStr;
use std::{
    io,
    path::Path,
    process::{Child, ChildStdout, Command, ExitStatus, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use rc_process::NoConsoleWindow as _;

use crate::archive::pipe::Watch;
use crate::recover::LockOrRecover as _;
use crate::{Result, VfsError};

/// The listing's arguments before the archive.
pub(super) const LIST: &[&str] = &["lt", "-v", "-c-", "-cfg-", "-p-", "-y", "-@", "-scf", "--"];
/// An entry's arguments before the archive and the entry.
pub(super) const PRINT: &[&str] = &["p", "-inul", "-c-", "-cfg-", "-p-", "-y", "-@", "--"];

/// How often a running print looks whether its reader went away.
const WATCH_EVERY: Duration = Duration::from_millis(50);

/// The listing of `archive` by `program`.
pub(super) fn list(program: &Path, archive: &Path) -> Command {
    let mut command = base(program);
    command.args(LIST).arg(archive);
    command
}

/// The entry `member` of `archive` printed by `program`.
pub(super) fn print(program: &Path, archive: &Path, member: &str) -> Command {
    let mut command = base(program);
    command.args(PRINT).arg(archive).arg(member);
    command
}

/// The program with nothing to read and nothing to say beyond standard output, no console window,
/// no shell, and a UTF-8 locale where the names on its command line and in its listing are bytes.
fn base(program: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .env_remove("RAR")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .no_console_window();
    if let Some(locale) = utf8_locale() {
        command.env("LC_ALL", locale);
    }
    command
}

/// The UTF-8 locale every system of its kind has; none on Windows, whose command line is UTF-16.
fn utf8_locale() -> Option<&'static str> {
    if cfg!(windows) {
        None
    } else if cfg!(target_os = "macos") {
        Some("en_US.UTF-8")
    } else {
        Some("C.UTF-8")
    }
}

/// A running UnRAR; killed and reaped when dropped before it ended.
pub(super) struct Running {
    child: Arc<Mutex<Child>>,
}

impl Running {
    /// Starts `command` and hands out its standard output.
    pub(super) fn start(mut command: Command, archive: &Path) -> Result<(Self, ChildStdout)> {
        let mut child = command.spawn().map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => VfsError::UnrarMissing {
                path: archive.to_path_buf(),
            },
            _ => VfsError::from_io(error, archive),
        })?;
        let stdout = child.stdout.take();
        // Dropped on the error below, the process is killed.
        let running = Self {
            child: Arc::new(Mutex::new(child)),
        };
        let stdout = stdout.ok_or_else(|| {
            VfsError::from_io(io::Error::other("UnRAR's output is not connected"), archive)
        })?;
        Ok((running, stdout))
    }

    /// Kills the process once the reader `watch` follows went away, until the returned guard
    /// is dropped: a cancelled copy stops UnRAR also while it unpacks towards the entry and
    /// prints nothing yet.
    pub(super) fn kill_when_gone(&self, watch: Watch) -> Watching {
        let done = Arc::new(AtomicBool::new(false));
        let child = Arc::clone(&self.child);
        let stop = Arc::clone(&done);
        let started = thread::Builder::new()
            .name("rc-archive-rar-watch".to_owned())
            .spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    if watch.check().is_err() {
                        let _ = child.lock_or_recover("rar.child").kill();
                        return;
                    }
                    thread::sleep(WATCH_EVERY);
                }
            });
        if let Err(error) = started {
            // The print still stops at the next chunk nobody takes.
            tracing::debug!(%error, "no watch on the UnRAR print");
        }
        Watching(done)
    }

    /// Kills the process; one that ended already stays as it ended.
    pub(super) fn kill(&self) {
        let _ = self.child.lock_or_recover("rar.child").kill();
    }

    /// Waits for the process to end.
    pub(super) fn wait(&self) -> io::Result<ExitStatus> {
        self.child.lock_or_recover("rar.child").wait()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let mut child = self.child.lock_or_recover("rar.child");
        if matches!(child.try_wait(), Ok(None)) {
            let _ = child.kill();
        }
        let _ = child.wait();
    }
}

/// Watches a print until dropped.
pub(super) struct Watching(Arc<AtomicBool>);

impl Drop for Watching {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// The error of an UnRAR that ended with `status` (`rar.txt`, "Exit values"): 3 a damaged
/// entry (a CRC), 10 no entry of that name, 11 a wrong or missing password, 255 stopped.
pub(super) fn status_error(status: ExitStatus, path: &Path) -> VfsError {
    let path = path.to_path_buf();
    match status.code() {
        Some(11) => VfsError::RarEncrypted { path },
        Some(10) => VfsError::NotFound { path },
        Some(3) => VfsError::ArchiveDamaged {
            path,
            reason: "UnRAR found a checksum error".to_owned(),
        },
        Some(code) => VfsError::ArchiveDamaged {
            path,
            reason: format!("UnRAR ended with exit code {code}"),
        },
        None => VfsError::ArchiveDamaged {
            path,
            reason: "UnRAR was stopped".to_owned(),
        },
    }
}

/// The arguments of a command, for the tests.
#[cfg(test)]
pub(super) fn arguments(command: &Command) -> Vec<std::ffi::OsString> {
    command.get_args().map(OsStr::to_os_string).collect()
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;
