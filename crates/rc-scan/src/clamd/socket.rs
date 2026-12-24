//! Whether a socket may get the content of files. Whoever can put a socket of his own in the place
//! of clamd's reads everything that is checked and can call it unsuspicious. So before the first
//! byte: the socket is one, nobody but root, its owner or this user can replace it, a folder above
//! it or a link on the way to it, and the program behind it belongs to root or to the socket's owner.
//!
//! Access lists beyond the permission bits are not read.

use std::{
    ffi::OsString,
    io,
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::{Component, Path, PathBuf},
};

use tokio::net::UnixStream;

const ROOT: u32 = 0;
/// The administrators of a Mac, to whom Homebrew's folders are open.
const MAC_ADMIN: u32 = 80;

/// Why a socket gets nothing.
#[derive(Debug)]
pub(super) enum Refused {
    /// The system's own answer.
    Io(io::Error),
    /// The check failed; the text is for the log.
    Untrusted(String),
}

impl From<io::Error> for Refused {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// A socket nobody else can replace.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Trusted {
    /// Without links on the way.
    pub(super) path: PathBuf,
    pub(super) owner: u32,
}

/// The links followed on one way, as many as Linux follows.
const MAX_LINKS: usize = 40;

/// Checks the socket at `path`, and on the way there, as the system walks it, every folder: those of
/// the path as it is written, those the links in it lie in, and those above the socket itself. A
/// link has to belong to root or to this user. In the tests the folders from `base` upwards are left
/// out.
pub(super) async fn check(path: &Path, base: Option<&Path>) -> Result<Trusted, Refused> {
    let me = own_user()?;
    let mut ahead = parts(path);
    let mut at = PathBuf::from("/");
    // Who the folders passed belong to: the socket's owner is known at the end only.
    let mut owners = Vec::new();
    let mut links = 0;
    let owner = loop {
        if !base.is_some_and(|base| base.starts_with(&at)) {
            let folder = tokio::fs::symlink_metadata(&at).await?;
            if others_write(folder.mode(), folder.gid()) {
                return Err(untrusted("other users may write to", &at));
            }
            owners.push((at.clone(), folder.uid()));
        }
        let Some(name) = ahead.pop() else {
            return Err(untrusted("no socket is", &at));
        };
        if name == ".." {
            // Nothing in `at` is a link, so this is the folder above.
            at.pop();
            continue;
        }
        let next = at.join(name);
        let meta = tokio::fs::symlink_metadata(&next).await?;
        if meta.file_type().is_symlink() {
            links += 1;
            if links > MAX_LINKS {
                return Err(untrusted("too many links lead to", path));
            }
            if ![ROOT, me].contains(&meta.uid()) {
                return Err(untrusted("another user made the link", &next));
            }
            let target = tokio::fs::read_link(&next).await?;
            if target.is_absolute() {
                at = PathBuf::from("/");
            }
            ahead.extend(parts(&target));
        } else if meta.is_dir() {
            at = next;
        } else if meta.file_type().is_socket() && ahead.is_empty() {
            at = next;
            break meta.uid();
        } else {
            return Err(untrusted("no socket is", &next));
        }
    };
    let strange = |of: &u32| ![ROOT, owner, me].contains(of);
    match owners.iter().find(|(_, of)| strange(of)) {
        Some((folder, _)) => Err(untrusted("another user owns", folder)),
        None => Ok(Trusted { path: at, owner }),
    }
}

/// The names in `path`, the first one last; `..` stays.
fn parts(path: &Path) -> Vec<OsString> {
    path.components()
        .rev()
        .filter_map(|part| match part {
            Component::Normal(name) => Some(name.to_owned()),
            Component::ParentDir => Some("..".into()),
            Component::RootDir | Component::CurDir | Component::Prefix(_) => None,
        })
        .collect()
}

fn untrusted(why: &str, path: &Path) -> Refused {
    Refused::Untrusted(format!("{why} {}", path.display()))
}

/// Whether anybody besides the owner and the administrators may change a folder's entries. A
/// folder like `/tmp` counts too: everybody may make the first socket of a name there.
fn others_write(mode: u32, group: u32) -> bool {
    let administrators = group == ROOT || (cfg!(target_os = "macos") && group == MAC_ADMIN);
    mode & 0o002 != 0 || (mode & 0o020 != 0 && !administrators)
}

/// Connects to the socket at `path` once it is checked. What was checked has to hold on the open
/// connection too: the system says who answers, and the way still leads to the same socket.
pub(super) async fn open(path: &Path, base: Option<&Path>) -> Result<UnixStream, Refused> {
    let socket = check(path, base).await?;
    let stream = connect(&socket).await?;
    if check(path, base).await? == socket {
        Ok(stream)
    } else {
        Err(untrusted("another socket is now at", path))
    }
}

/// Connects and asks the system who answers.
async fn connect(socket: &Trusted) -> Result<UnixStream, Refused> {
    let stream = UnixStream::connect(&socket.path).await?;
    let peer = stream.peer_cred()?.uid();
    if peer == ROOT || peer == socket.owner {
        Ok(stream)
    } else {
        Err(untrusted("another user's program is behind", &socket.path))
    }
}

/// The user this program runs as, told by the system about a connection to itself.
pub(super) fn own_user() -> io::Result<u32> {
    let (stream, _other) = UnixStream::pair()?;
    Ok(stream.peer_cred()?.uid())
}

#[cfg(test)]
#[path = "socket_tests.rs"]
mod tests;
