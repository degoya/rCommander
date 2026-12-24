//! Moving a plugin's folder on Windows while something still looks into it: a folder cannot be
//! renamed as long as a file in it is open, and a virus scanner opens each file just written.

use std::{
    io,
    path::Path,
    time::{Duration, Instant},
};

/// How often the move is tried again.
const RETRY_INTERVAL: Duration = Duration::from_millis(50);

/// How long a move waits. Short: the start of the program moves the bundled plugins, and a folder
/// another window holds for good is reported, not waited for.
const RELEASE_WAIT: Duration = Duration::from_secs(2);

/// Renames the folder `from` to `to`; on Windows tried again for up to [`RELEASE_WAIT`] while the
/// answer is an access or a sharing violation. Elsewhere the first answer is the answer.
pub(crate) fn rename_folder(from: &Path, to: &Path) -> io::Result<()> {
    until_released(RELEASE_WAIT, held, || std::fs::rename(from, to))
}

/// Windows' errors for a folder with an open file in it.
fn held(error: &io::Error) -> bool {
    cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32))
}

fn until_released(
    wait: Duration,
    held: impl Fn(&io::Error) -> bool,
    mut rename: impl FnMut() -> io::Result<()>,
) -> io::Result<()> {
    let started = Instant::now();
    loop {
        match rename() {
            Err(error) if held(&error) && started.elapsed() < wait => {
                std::thread::sleep(RETRY_INTERVAL);
            }
            answer => return answer,
        }
    }
}

#[cfg(test)]
#[path = "release_wait_tests.rs"]
mod tests;
