use rc_engine::{Drive, DriveGroup, DriveKind, DriveState, VfsPath};

use super::{Remote, build, device_name, free_text, parse_remote};
use crate::i18n::t;

fn drive(id: &str, group: DriveGroup, kind: DriveKind, label: &str) -> Drive {
    Drive {
        id: id.to_owned(),
        group,
        kind,
        label: label.to_owned(),
        root: Some(VfsPath::local(id)),
        state: DriveState::Ready,
        volume: None,
        space: None,
        folder: Vec::new(),
        favourite: false,
        folder_buttons: Vec::new(),
        terminal: false,
        remote: None,
    }
}

fn share(id: &str, label: &str, remote: Option<&str>) -> Drive {
    let mut drive = drive(id, DriveGroup::Drives, DriveKind::Network, label);
    drive.remote = remote.map(str::to_owned);
    drive
}

fn fixed(id: &str, label: &str) -> Drive {
    drive(id, DriveGroup::Drives, DriveKind::Fixed, label)
}

fn remote(host: &str, share: &str) -> Option<Remote> {
    Some(Remote {
        host: host.to_owned(),
        share: share.to_owned(),
    })
}

#[test]
fn the_root_is_the_computer() {
    assert_eq!(device_name(&fixed("/", "/")), t!("drives.computer"));
}

#[test]
fn the_home_folder_is_home_by_its_label() {
    assert_eq!(device_name(&fixed("/Users/jo", "~")), t!("drives.home"));
    assert_eq!(device_name(&fixed("/Users/jo", "jo")), "jo");
}

#[test]
fn a_volume_name_wins_over_the_label() {
    let mut drive = fixed("/Volumes/x", "x");
    drive.volume = Some(" Backup ".to_owned());
    assert_eq!(device_name(&drive), "Backup");
}

#[test]
fn without_a_name_the_label_loses_its_colon() {
    assert_eq!(device_name(&fixed("C:", "C:")), "C");
    let mut blank = fixed("D:", "D:");
    blank.volume = Some("  ".to_owned());
    assert_eq!(device_name(&blank), "D");
    assert_eq!(device_name(&fixed("E::", "E::")), "E:");
    assert_eq!(device_name(&fixed(":", ":")), ":");
}

#[test]
fn a_share_that_is_no_utf8_stays_as_written() {
    assert_eq!(parse_remote("smb://h/caf%E9"), remote("h", "caf%E9"));
}

#[test]
fn smb_urls_split_into_host_and_share() {
    assert_eq!(
        parse_remote("smb://192.0.2.10/Docker"),
        remote("192.0.2.10", "Docker")
    );
    assert_eq!(
        parse_remote("smb://jo@nas.local/Media/Films"),
        remote("nas.local", "Media")
    );
}

#[test]
fn unc_and_double_slash_remotes_split() {
    assert_eq!(parse_remote("\\\\srv\\data"), remote("srv", "data"));
    assert_eq!(parse_remote("//srv/data"), remote("srv", "data"));
    assert_eq!(parse_remote("//GUEST:pw@srv/data"), remote("srv", "data"));
}

#[test]
fn encoded_remotes_are_decoded() {
    assert_eq!(
        parse_remote("smb://my%20nas/Family%20Photos"),
        remote("my nas", "Family Photos")
    );
    assert_eq!(parse_remote("smb://h/100%"), remote("h", "100%"));
    assert_eq!(parse_remote("smb://h/a%zzb"), remote("h", "a%zzb"));
    assert_eq!(parse_remote("smb://h/%+1"), remote("h", "%+1"));
    assert_eq!(parse_remote("smb://h/%-1"), remote("h", "%-1"));
}

#[test]
fn a_port_or_the_colon_of_an_nfs_path_is_not_part_of_the_host() {
    assert_eq!(parse_remote("smb://nas:445/x"), remote("nas", "x"));
    assert_eq!(parse_remote("nas:/vol/x"), remote("nas", "vol/x"));
    assert_eq!(parse_remote("nas:/"), remote("nas", ""));
    assert_eq!(parse_remote("[fe80::1]:445"), remote("[fe80::1]", ""));
    assert_eq!(parse_remote("smb://[fe80::1]/x"), remote("[fe80::1]", "x"));
    assert_eq!(parse_remote("smb://fe80::1/x"), remote("fe80::1", "x"));
    assert_eq!(parse_remote("smb://:445/x"), None);
}

#[test]
fn a_remote_without_a_share_or_a_host() {
    assert_eq!(parse_remote("smb://srv"), remote("srv", ""));
    assert_eq!(parse_remote("smb://srv/"), remote("srv", ""));
    assert_eq!(parse_remote(""), None);
    assert_eq!(parse_remote("smb:///share"), None);
}

#[test]
fn devices_are_the_local_volumes_devices_and_distributions() {
    let drives = [
        fixed("/", "/"),
        drive("/m", DriveGroup::Drives, DriveKind::Removable, "stick"),
        share("/n", "n", Some("smb://h/n")),
        drive("device:1", DriveGroup::Devices, DriveKind::Device, "Phone"),
        drive("Debian", DriveGroup::Wsl, DriveKind::Wsl, "Debian"),
        drive("plugin:1", DriveGroup::Plugins, DriveKind::Plugin, "Demo"),
        drive("server:1", DriveGroup::Servers, DriveKind::Server, "web"),
    ];
    let sections = build(&drives);
    let names: Vec<&str> = sections.devices.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(
        names,
        [t!("drives.computer"), "stick", "Phone", "Debian", "Demo"]
    );
    assert_eq!(sections.connections.len(), 1);
    assert_eq!(sections.connections[0].id, "server:1");
}

#[test]
fn shares_group_under_their_server_in_first_seen_order() {
    let drives = [
        share("/a", "a", Some("smb://beta/One")),
        share("/b", "b", Some("smb://alpha/Two")),
        share("/c", "c", Some("//BETA/Three")),
        share("/d", "d", Some("smb://beta.local./Four")),
    ];
    let hosts = build(&drives).hosts;
    assert_eq!(hosts.len(), 2);
    assert_eq!(hosts[0].host, "beta");
    let names: Vec<&str> = hosts[0].shares.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["One", "Three", "Four"]);
    assert_eq!(hosts[1].host, "alpha");
}

#[test]
fn a_share_without_a_remote_keeps_its_label_under_no_host() {
    let drives = [
        share("/a", "Orphan", None),
        share("/b", "Bare", Some("smb://srv")),
    ];
    let hosts = build(&drives).hosts;
    assert_eq!(hosts[0].host, "");
    assert_eq!(hosts[0].shares[0].name, "Orphan");
    assert_eq!(hosts[1].host, "srv");
    assert_eq!(hosts[1].shares[0].name, "Bare");
}

#[test]
fn a_share_of_no_known_server_is_not_one_of_a_server_named_local() {
    let drives = [
        share("/a", "Orphan", None),
        share("/b", "b", Some("smb://.local/x")),
    ];
    assert_eq!(build(&drives).hosts.len(), 2);
}

#[test]
fn a_ready_drive_shows_only_its_free_amount() {
    let mut drive = share("/a", "a", None);
    assert_eq!(free_text(&drive), "");
    drive.space = Some(rc_engine::DriveSpace {
        free: 349 << 30,
        total: 403 << 30,
    });
    assert_eq!(free_text(&drive), "349 GiB");
    drive.state = DriveState::NotReady;
    assert_eq!(free_text(&drive), "Not ready");
}

#[test]
fn two_exports_of_one_server_keep_their_own_names() {
    assert_eq!(parse_remote("nas:/vol/a"), remote("nas", "vol/a"));
    assert_eq!(parse_remote("nas:/vol/b"), remote("nas", "vol/b"));
    assert_eq!(
        parse_remote("smb://nas/Media/Films"),
        remote("nas", "Media")
    );
}

#[test]
fn every_drive_stands_in_exactly_one_section() {
    let groups = [
        DriveGroup::Drives,
        DriveGroup::Devices,
        DriveGroup::Wsl,
        DriveGroup::Servers,
        DriveGroup::Plugins,
    ];
    let kinds = [
        DriveKind::Fixed,
        DriveKind::Removable,
        DriveKind::Network,
        DriveKind::Device,
        DriveKind::Wsl,
        DriveKind::Server,
        DriveKind::Plugin,
    ];
    for group in groups {
        for kind in kinds {
            let drives = [drive("x", group, kind, "x")];
            let found = build(&drives);
            let shares: usize = found.hosts.iter().map(|host| host.shares.len()).sum();
            let listed = found.devices.len() + found.connections.len() + shares;
            assert_eq!(listed, 1, "{group:?} {kind:?}");
        }
    }
}
