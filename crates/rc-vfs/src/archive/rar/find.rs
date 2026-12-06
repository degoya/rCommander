//! Where the UnRAR program is (RC-120-08), in this order: the program the person chose
//! (`archive.unrar_path`), then on Windows WinRAR's `UnRAR.exe` in `%ProgramFiles%\WinRAR` and
//! `%ProgramFiles(x86)%\WinRAR`, then `unrar.exe` or `UnRAR.exe` in a folder of the `PATH`; on
//! Linux and macOS `unrar` in a folder of the `PATH`, `/opt/homebrew/bin` and `/usr/local/bin`
//! included (a program started from the Dock gets a short `PATH`). Nothing is shipped.
//!
//! Only absolute folders count: a `.` or an empty entry of the `PATH` would run a program lying
//! in whatever folder the process happens to be in. The places of both systems are plain data
//! from the environment, built and tested on every system; which list is asked is the only
//! thing that depends on where rCommander runs.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

/// The folders of macOS' and Linux' own packages that a short `PATH` lacks.
const UNIX_EXTRA: &[&str] = &["/opt/homebrew/bin", "/usr/local/bin"];

/// The UnRAR program to read RAR archives with: `chosen` when it is a program, else the first
/// one found where this system keeps it. Looks at a few files; run it off the UI thread.
#[must_use]
pub fn find_unrar(chosen: Option<&Path>) -> Option<PathBuf> {
    let env = |name: &str| std::env::var_os(name);
    let places = if cfg!(windows) {
        windows_places(&env)
    } else {
        unix_places(&env)
    };
    first(chosen, &places)
}

/// `chosen` when it is a program, else the first of `places` that is one.
pub(super) fn first(chosen: Option<&Path>, places: &[PathBuf]) -> Option<PathBuf> {
    chosen
        .filter(|chosen| !chosen.as_os_str().is_empty())
        .into_iter()
        .chain(places.iter().map(PathBuf::as_path))
        .find(|candidate| is_program(candidate))
        .map(Path::to_path_buf)
}

/// Where Windows keeps UnRAR, in order.
pub(super) fn windows_places(env: &dyn Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let mut places: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)"]
        .iter()
        .filter_map(|name| env(name))
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join("WinRAR").join("UnRAR.exe"))
        .collect();
    for dir in path_dirs(env("PATH")) {
        places.push(dir.join("unrar.exe"));
        places.push(dir.join("UnRAR.exe"));
    }
    places
}

/// Where Linux and macOS keep `unrar`, in order.
pub(super) fn unix_places(env: &dyn Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let mut dirs = path_dirs(env("PATH"));
    for extra in UNIX_EXTRA {
        let extra = PathBuf::from(extra);
        if !dirs.contains(&extra) {
            dirs.push(extra);
        }
    }
    dirs.into_iter().map(|dir| dir.join("unrar")).collect()
}

/// The absolute folders of a `PATH`, in order.
fn path_dirs(path: Option<OsString>) -> Vec<PathBuf> {
    path.map(|path| {
        std::env::split_paths(&path)
            .filter(|dir| dir.is_absolute())
            .collect()
    })
    .unwrap_or_default()
}

/// A file that can run: on Unix one with an execute bit.
fn is_program(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        metadata.is_file() && (metadata.permissions().mode() & 0o111) != 0
    }
    #[cfg(not(unix))]
    {
        metadata.is_file()
    }
}

#[cfg(test)]
#[path = "find_tests.rs"]
mod tests;
