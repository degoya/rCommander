//! The favorites column in sections (`panels.favorites_sections`): Devices, Connections and
//! Shares by server, from the drives as listed, each under a plain name - the volume's,
//! "Computer" for the root, "Home" for the home folder, the share's own name under its server.
//! Pure data, tested without a window; `sections_view.rs` draws them.

use rc_engine::{Drive, DriveGroup, DriveKind, DriveState, percent_decode};

use super::{actions::is_network, view::human_size};
use crate::i18n::t;

/// A drive with the plain name the column shows for it.
#[derive(Debug, PartialEq, Eq)]
pub struct Named<'a> {
    pub drive: &'a Drive,
    pub name: String,
}

/// A file server and the mounted shares of it, in the order they were listed.
#[derive(Debug, PartialEq, Eq)]
pub struct Host<'a> {
    /// The server's name or address; empty for shares whose remote is unknown.
    pub host: String,
    pub shares: Vec<Named<'a>>,
}

/// The sections of the column below its favorites.
#[derive(Debug, PartialEq, Eq)]
pub struct Sections<'a> {
    pub devices: Vec<Named<'a>>,
    pub connections: Vec<&'a Drive>,
    pub hosts: Vec<Host<'a>>,
}

/// The host and the share name of a remote folder.
#[derive(Debug, PartialEq, Eq)]
pub struct Remote {
    pub host: String,
    pub share: String,
}

/// The free space of a ready drive as a short amount, "Not ready" for a drive that cannot be
/// read; empty when nothing is known.
pub fn free_text(drive: &Drive) -> String {
    match (drive.state, drive.space) {
        (DriveState::Ready, Some(space)) => human_size(space.free),
        (DriveState::NotReady, _) => t!("drives.not_ready").to_owned(),
        _ => String::new(),
    }
}

/// Groups `drives`.
pub fn build(drives: &[Drive]) -> Sections<'_> {
    let devices = drives
        .iter()
        .filter(|drive| is_device(drive))
        .map(|drive| Named {
            drive,
            name: device_name(drive),
        })
        .collect();
    let connections = drives
        .iter()
        .filter(|drive| drive.group == DriveGroup::Servers)
        .collect();
    Sections {
        devices,
        connections,
        hosts: hosts(drives),
    }
}

fn is_device(drive: &Drive) -> bool {
    match drive.group {
        DriveGroup::Drives => drive.kind != DriveKind::Network,
        DriveGroup::Devices | DriveGroup::Wsl | DriveGroup::Plugins => true,
        DriveGroup::Servers => false,
    }
}

/// The plain name of a device: Computer, Home, the volume name, else the label without its colon.
pub fn device_name(drive: &Drive) -> String {
    if drive.id == "/" {
        return t!("drives.computer").to_owned();
    }
    if drive.label == "~" {
        return t!("drives.home").to_owned();
    }
    match drive.volume.as_deref().map(str::trim) {
        Some(volume) if !volume.is_empty() => volume.to_owned(),
        _ => {
            let name = drive.label.strip_suffix(':').unwrap_or(&drive.label);
            if name.is_empty() { &drive.label } else { name }.to_owned()
        }
    }
}

/// The network drives grouped under their servers, servers in the order they first appear.
fn hosts(drives: &[Drive]) -> Vec<Host<'_>> {
    let mut hosts: Vec<Host<'_>> = Vec::new();
    for drive in drives.iter().filter(|drive| is_network(drive)) {
        let remote = drive.remote.as_deref().and_then(parse_remote);
        let host = remote.as_ref().map_or_else(String::new, |r| r.host.clone());
        let name = match remote {
            Some(Remote { share, .. }) if !share.is_empty() => share,
            _ => drive.label.clone(),
        };
        let share = Named { drive, name };
        match hosts.iter_mut().find(|known| same_host(&known.host, &host)) {
            Some(known) => known.shares.push(share),
            None => hosts.push(Host {
                host,
                shares: vec![share],
            }),
        }
    }
    hosts
}

/// Whether two host names are the same server: case and a `.local` or trailing dot aside. A share
/// of no known server (an empty host) is never the same as one of a named server.
fn same_host(a: &str, b: &str) -> bool {
    fn plain(host: &str) -> String {
        let host = host.trim_end_matches('.').to_lowercase();
        host.strip_suffix(".local").unwrap_or(&host).to_owned()
    }
    a.is_empty() == b.is_empty() && plain(a) == plain(b)
}

/// The host and share of `smb://user@host:port/Share`, `//host/Share`, `host:/path` or
/// `\\host\share`, with percent-encoding undone; `None` without a host.
pub fn parse_remote(remote: &str) -> Option<Remote> {
    let remote = remote.trim().replace('\\', "/");
    let rest = match remote.split_once("://") {
        Some((_, rest)) => rest,
        None => remote.strip_prefix("//").unwrap_or(&remote),
    };
    let mut parts = rest.split('/');
    let authority = parts.next()?;
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let decode = |text: &str| percent_decode(text).unwrap_or_else(|| text.to_owned());
    let host = decode(without_port(host));
    if host.is_empty() {
        return None;
    }
    // An SMB share is the first name of the path; an NFS export is the whole path, so two exports of
    // one server stay apart.
    let nfs = !remote.contains("//") && authority.contains(':');
    let share = if nfs {
        let path: Vec<&str> = parts.filter(|part| !part.is_empty()).collect();
        Some(decode(&path.join("/"))).filter(|name| !name.is_empty())
    } else {
        parts.find(|part| !part.is_empty()).map(decode)
    };
    Some(Remote {
        host,
        share: share.unwrap_or_default(),
    })
}

/// `host` without a `:port` or the `:` of NFS's `host:/path`; a bracketed IPv6 address keeps its
/// brackets, a bare one (several colons) is left whole.
fn without_port(host: &str) -> &str {
    if host.starts_with('[') {
        return host.find(']').map_or(host, |end| &host[..=end]);
    }
    match host.split_once(':') {
        Some((name, rest)) if !rest.contains(':') => name,
        _ => host,
    }
}

#[cfg(test)]
#[path = "sections_tests.rs"]
mod tests;
