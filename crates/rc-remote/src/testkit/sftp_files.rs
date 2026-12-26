//! The test server's changes of a file's rights, owner and times, and its links, on the disk under
//! it.

use std::{
    ffi::{OsStr, OsString},
    fs, io,
    path::Path,
    time::{Duration, SystemTime},
};

use russh_sftp::protocol::FileAttributes;

/// `SETSTAT` without the owner, which a test that is not root cannot change.
pub(super) fn change(path: &Path, attrs: &FileAttributes) -> io::Result<()> {
    set_permissions(path, attrs.permissions)?;
    match times(attrs) {
        // Not through a `File::open` handle: Windows sets times only on a handle opened for
        // writing attributes, and opens no directory without backup semantics - `fs::set_times`
        // opens it so.
        Some(times) => fs::set_times(path, times),
        None => Ok(()),
    }
}

/// `FSETSTAT`, the same on an open file.
pub(super) fn change_open(file: &fs::File, attrs: &FileAttributes) -> io::Result<()> {
    #[cfg(unix)]
    if let Some(mode) = attrs.permissions {
        use std::os::unix::fs::PermissionsExt as _;
        file.set_permissions(fs::Permissions::from_mode(mode & 0o7777))?;
    }
    match times(attrs) {
        Some(times) => file.set_times(times),
        None => Ok(()),
    }
}

/// The owner a request gives, as it is noted: `1000:1000`, or nothing.
pub(super) fn owner(attrs: &FileAttributes) -> String {
    match (attrs.uid, attrs.gid) {
        (Some(uid), Some(gid)) => format!("{uid}:{gid}"),
        _ => String::new(),
    }
}

/// `MKDIR`, with the rights asked for as OpenSSH's `sftp-server` gives them.
pub(super) fn make_dir(path: &Path, attrs: &FileAttributes) -> io::Result<()> {
    #[cfg(unix)]
    if let Some(mode) = attrs.permissions {
        use std::os::unix::fs::DirBuilderExt as _;
        return fs::DirBuilder::new().mode(mode & 0o7777).create(path);
    }
    #[cfg(not(unix))]
    let _ = attrs;
    fs::create_dir(path)
}

fn times(attrs: &FileAttributes) -> Option<fs::FileTimes> {
    let mtime = attrs.mtime?;
    let at = |secs: u32| SystemTime::UNIX_EPOCH + Duration::from_secs(u64::from(secs));
    Some(
        fs::FileTimes::new()
            .set_accessed(at(attrs.atime.unwrap_or(mtime)))
            .set_modified(at(mtime)),
    )
}

#[cfg(unix)]
pub(super) fn set_permissions(path: &Path, mode: Option<u32>) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    match mode {
        Some(mode) => fs::set_permissions(path, fs::Permissions::from_mode(mode & 0o7777)),
        None => Ok(()),
    }
}

#[cfg(not(unix))]
pub(super) fn set_permissions(path: &Path, mode: Option<u32>) -> io::Result<()> {
    let Some(mode) = mode else {
        return Ok(());
    };
    let mut permissions = fs::metadata(path)?.permissions();
    permissions.set_readonly(mode & 0o222 == 0);
    fs::set_permissions(path, permissions)
}

#[cfg(unix)]
pub(super) fn make_link(target: &str, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(not(unix))]
pub(super) fn make_link(_target: &str, _link: &Path) -> io::Result<()> {
    Err(io::Error::from(io::ErrorKind::Unsupported))
}

/// The entry of `dir` that `name` stands for when case does not count, one that differs from it
/// only in ASCII case; `None` when `name` itself is there or nothing matches, so it is taken as
/// written.
pub(super) fn folded(dir: &Path, name: &OsStr) -> Option<OsString> {
    if fs::symlink_metadata(dir.join(name)).is_ok() {
        return None;
    }
    let wanted = name.to_str()?;
    fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.file_name())
        .find(|found| {
            found
                .to_str()
                .is_some_and(|found| found.eq_ignore_ascii_case(wanted))
        })
}
