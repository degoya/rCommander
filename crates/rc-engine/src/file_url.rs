//! `file:///<absolute path>` as a place on this machine (RC-120-51): the one reading of the
//! scheme, for [`crate::Engine::locate`] and for every guard that judges a written location
//! before a command reads it. The window writes the scheme where a plain path would stay on another
//! file system: the offered target of a copy (RC-130-96) and the folder of a scan result.
//!
//! The host is empty or `localhost`; any other is refused, as is a relative path: the scheme is
//! no second way to write a network share. The `%XX` escapes are undone exactly once, here,
//! before anything judges the path (`%2541` is `%41`), with the decoder of `smb://`
//! (`drives/share.rs`). A raw `?` or `#` is refused, not dropped as a query or a fragment: in a
//! name they are `%3F` and `%23`. What comes out is an ordinary local path and is judged as if
//! it had been written so - a UNC path behind the scheme is a UNC path.

use std::path::PathBuf;

use rc_vfs::VfsPath;

use crate::{commands::resolve_path, drives::share::decode, remote::strip_scheme};

/// The scheme, read in any case.
pub const SCHEME: &str = "file://";

/// The only host besides none.
const THIS_MACHINE: &str = "localhost";

const NOT_ABSOLUTE: &str = "it needs an absolute path, as in file:///home/me or file:///C:/data";

/// The local path `written` names when it is a `file://` location: its escapes undone, on
/// Windows the slash before a drive dropped (`file:///C:/data` is `C:/data`). `None` for
/// anything else, which is a path or another scheme's location.
///
/// # Errors
///
/// Why a `file://` location is not read, for [`crate::EngineError::LocationInvalid`].
#[must_use]
pub fn local_path(written: &str) -> Option<Result<String, &'static str>> {
    let rest = strip_scheme(written, SCHEME)?;
    Some(read(rest, cfg!(windows)))
}

/// The place [`local_path`] names: on the local backend, `.` and `..` folded.
///
/// # Errors
///
/// As [`local_path`].
#[must_use]
pub fn place(written: &str) -> Option<Result<VfsPath, &'static str>> {
    let read = local_path(written)?;
    Some(read.and_then(|path| {
        let place = resolve_path(&VfsPath::local(PathBuf::new()), &path);
        if place.path.is_absolute() {
            Ok(place)
        } else {
            Err(NOT_ABSOLUTE)
        }
    }))
}

/// What follows the scheme as a local path; `windows` is whether a path needs a drive or a share
/// to be absolute.
fn read(rest: &str, windows: bool) -> Result<String, &'static str> {
    if rest.contains(['?', '#']) {
        return Err("a ? or # in a name is written %3F or %23");
    }
    let Some(slash) = rest.find('/') else {
        return Err(NOT_ABSOLUTE);
    };
    let (host, path) = rest.split_at(slash);
    if !host.is_empty() && !host.eq_ignore_ascii_case(THIS_MACHINE) {
        return Err(
            "only this machine is read, as file:///<path> or file://localhost/<path>; \
             a share is written as its path",
        );
    }
    let Some(path) = decode(path) else {
        return Err("its escapes are no UTF-8 text");
    };
    if path.contains('\0') {
        return Err("a path holds no NUL");
    }
    if !windows {
        return Ok(path);
    }
    // `path` starts with the slash that ended the host.
    let below = path.get(1..).unwrap_or_default();
    if drive_and_root(below) || starts_a_share(below) {
        // `/C:/data` is `C:/data`, `/\\nas\share` is `\\nas\share`.
        Ok(below.to_owned())
    } else if starts_a_share(&path) {
        // `file:////nas/share`.
        Ok(path)
    } else {
        Err(NOT_ABSOLUTE)
    }
}

/// Whether `text` starts with a drive and a separator: `C:/` or `C:\`.
fn drive_and_root(text: &str) -> bool {
    rc_vfs::drive_letter(text).is_some() && text.get(2..).is_some_and(starts_with_separator)
}

/// Whether `text` starts with two separators, as a share or a device path does.
fn starts_a_share(text: &str) -> bool {
    starts_with_separator(text) && text.get(1..).is_some_and(starts_with_separator)
}

fn starts_with_separator(text: &str) -> bool {
    text.starts_with(['/', '\\'])
}

#[cfg(test)]
#[path = "file_url_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "file_url_engine_tests.rs"]
mod engine_tests;
