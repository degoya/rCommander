use std::path::{Path, PathBuf};

use super::{Bar, Header, breadcrumb, drawn, look, remote_breadcrumb};
use crate::theme;

fn labels(path: &str) -> Vec<(String, PathBuf)> {
    breadcrumb(Path::new(path))
}

#[cfg(not(windows))]
#[test]
fn every_segment_leads_to_its_directory() {
    assert_eq!(
        labels("/home/user/docs"),
        [
            ("/".to_owned(), PathBuf::from("/")),
            ("home".to_owned(), PathBuf::from("/home")),
            ("user".to_owned(), PathBuf::from("/home/user")),
            ("docs".to_owned(), PathBuf::from("/home/user/docs")),
        ]
    );
    assert_eq!(labels("/"), [("/".to_owned(), PathBuf::from("/"))]);
}

#[cfg(windows)]
#[test]
fn a_drive_and_a_share_are_one_segment_with_their_root() {
    assert_eq!(
        labels(r"C:\Users\me"),
        [
            (r"C:\".to_owned(), PathBuf::from(r"C:\")),
            ("Users".to_owned(), PathBuf::from(r"C:\Users")),
            ("me".to_owned(), PathBuf::from(r"C:\Users\me")),
        ]
    );
    let share = labels(r"\\wsl.localhost\Ubuntu\home");
    assert_eq!(share[0].0, r"\\wsl.localhost\Ubuntu\");
    assert_eq!(share[1].1, PathBuf::from(r"\\wsl.localhost\Ubuntu\home"));
}

#[test]
fn a_server_path_starts_with_its_location_on_every_platform() {
    let crumbs = remote_breadcrumb("sftp://box", Path::new("/home/tester"));
    assert_eq!(
        crumbs,
        [
            ("sftp://box/".to_owned(), PathBuf::from("/")),
            ("home".to_owned(), PathBuf::from("/home")),
            ("tester".to_owned(), PathBuf::from("/home/tester")),
        ]
    );
    assert_eq!(
        remote_breadcrumb("sftp://box", Path::new("/")),
        [("sftp://box/".to_owned(), PathBuf::from("/"))]
    );
}

/// RC-070-03: a panel on an FTP server writes its location with the connection's name, as the
/// drive bar knows it - what the path prompt starts with and takes back.
#[tokio::test]
async fn an_ftp_location_is_written_with_its_connection_name() {
    use rc_engine::{Drive, DriveGroup, DriveKind, DriveState, VfsPath};
    use rc_vfs::BackendId;

    use crate::app::{Message, drive_bar::DriveMessage, harness::Harness};

    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = Harness::headless(root.path()).await;
    let server = Drive {
        id: "server:5".to_owned(),
        group: DriveGroup::Servers,
        kind: DriveKind::Server,
        label: "nas".to_owned(),
        root: Some(VfsPath {
            backend: BackendId::Ftp { connection_id: 5 },
            path: "/".into(),
        }),
        state: DriveState::Unknown,
        volume: None,
        space: None,
        folder: Vec::new(),
        favourite: true,
        folder_buttons: Vec::new(),
        terminal: false,
        remote: None,
    };
    harness
        .send(Message::Drive(DriveMessage::Listed(Ok(vec![server]))))
        .await;
    let at = |path: &str| VfsPath {
        backend: BackendId::Ftp { connection_id: 5 },
        path: path.into(),
    };
    assert_eq!(
        harness.app.location_text(&at("/pub/My Files")),
        "ftp://nas/pub/My Files"
    );
    assert_eq!(harness.app.location_text(&at("/")), "ftp://nas/");
}

#[test]
fn the_active_path_changes_its_colour_and_keeps_its_font() {
    let list = theme::fonts::list();
    let tokens = theme::tokens(true);
    let (active_font, active_colour) = look(list, true, tokens);
    let (other_font, other_colour) = look(list, false, tokens);
    assert_eq!(active_font, list.font);
    assert_eq!(other_font, list.font);
    assert_ne!(active_colour, other_colour);
}

/// A phone's folder is offered as `device://<name>/...`, so the copy dialog's target keeps the
/// phone instead of naming a folder on the other panel's drive (RC-110-16); the device's id
/// stands in for a name two devices share.
#[tokio::test]
async fn a_device_location_is_written_with_its_name_or_its_id() {
    use rc_engine::{Drive, DriveGroup, DriveKind, DriveState, VfsPath};
    use rc_vfs::BackendId;

    use crate::app::{Message, drive_bar::DriveMessage, harness::Harness};

    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = Harness::headless(root.path()).await;
    let phone = |id: &str| Drive {
        id: format!("device:{id}"),
        group: DriveGroup::Devices,
        kind: DriveKind::Device,
        label: "Pixel 8".to_owned(),
        root: Some(VfsPath {
            backend: BackendId::Device { device: id.into() },
            path: "/".into(),
        }),
        state: DriveState::Unknown,
        volume: None,
        space: None,
        folder: Vec::new(),
        favourite: false,
        folder_buttons: Vec::new(),
        terminal: false,
        remote: None,
    };
    let at = |id: &str, path: &str| VfsPath {
        backend: BackendId::Device { device: id.into() },
        path: path.into(),
    };
    harness
        .send(Message::Drive(DriveMessage::Listed(Ok(vec![phone("p1")]))))
        .await;
    assert_eq!(
        harness
            .app
            .location_text(&at("p1", "/Internal storage/Download")),
        "device://Pixel 8/Internal storage/Download"
    );
    harness
        .send(Message::Drive(DriveMessage::Listed(Ok(vec![
            phone("p1"),
            phone("p2"),
        ]))))
        .await;
    assert_eq!(
        harness.app.location_text(&at("p2", "/Internal storage")),
        "device://p2/Internal storage"
    );
}

/// The breadcrumb bar counts what the panel lists, `..` not among it: hidden files and the quick
/// filter follow the panel, and the free space is the drive line's (none while the drive is not
/// ready).
#[tokio::test]
async fn the_count_is_what_the_panel_lists_and_the_space_the_drive_lines() {
    use rc_engine::{Command, Drive, DriveGroup, DriveKind, DriveSpace, DriveState, VfsPath};

    use crate::app::{
        Message,
        drive_bar::DriveMessage,
        harness::{Harness, tree},
    };

    let dir = tree(&[
        ("a.txt", "x"),
        ("b.txt", "x"),
        ("c.md", "x"),
        (".hidden", "x"),
        ("sub/inner.txt", "x"),
    ]);
    let mut harness = Harness::headless(dir.path()).await;
    // A leading dot hides a file on Unix alone; Windows hides by attribute, so `.hidden` is
    // listed there from the start.
    let listed_at_first = if cfg!(windows) { 5 } else { 4 };
    assert_eq!(count_and_space(&harness.app), (listed_at_first, None));

    let drive = |state, space| Drive {
        id: dir.path().display().to_string(),
        group: DriveGroup::Drives,
        kind: DriveKind::Fixed,
        label: "data".to_owned(),
        root: Some(VfsPath::local(dir.path())),
        state,
        volume: None,
        space,
        folder: Vec::new(),
        favourite: false,
        folder_buttons: Vec::new(),
        terminal: false,
        remote: None,
    };
    let space = Some(DriveSpace {
        free: 15 << 30,
        total: 100 << 30,
    });
    let listed = |drive| Message::Drive(DriveMessage::Listed(Ok(vec![drive])));
    harness.send(listed(drive(DriveState::Ready, space))).await;
    assert_eq!(
        count_and_space(&harness.app),
        (listed_at_first, Some(15 << 30))
    );
    harness
        .send(listed(drive(DriveState::NotReady, space)))
        .await;
    assert_eq!(count_and_space(&harness.app), (listed_at_first, None));

    let engine = harness.app.engine().clone();
    engine
        .dispatch(Command::ToggleHidden { show: Some(true) })
        .await
        .expect("hidden shown");
    harness.settle().await;
    assert_eq!(count_and_space(&harness.app).0, 5);
    engine
        .dispatch(Command::Filter {
            panel: None,
            pattern: Some("*.txt".to_owned()),
            last: false,
        })
        .await
        .expect("filtered");
    harness.settle().await;
    assert_eq!(count_and_space(&harness.app).0, 2);
}

fn count_and_space(app: &crate::app::App) -> (usize, Option<u64>) {
    let info = app.path_info(rc_engine::PanelId::Left);
    (info.items, info.free)
}

/// The header follows the setting through off, on, off, on; the info line goes with it.
#[tokio::test]
async fn the_setting_picks_the_header() {
    let dir = crate::app::harness::tree(&[("a.txt", "x")]);
    let mut harness = crate::app::harness::Harness::headless(dir.path()).await;
    assert_eq!(harness.app.header(), Header::Plain);
    for on in [true, false, true] {
        harness.app.drive_bar.line.breadcrumbs = on;
        let header = harness.app.header();
        assert_eq!(header, if on { Header::Crumbs } else { Header::Plain });
        assert_eq!(drawn(false, header).info, on);
    }
    assert_eq!(
        harness.app.path_info(rc_engine::PanelId::Left).items,
        1,
        "the info line counts the listed entries"
    );
    assert_eq!(harness.app.header(), Header::Crumbs);
}

/// An open path prompt keeps the info line of the breadcrumb header in the bar the app draws.
#[tokio::test]
async fn an_open_path_prompt_keeps_the_info_line() {
    let dir = crate::app::harness::tree(&[("a.txt", "x")]);
    let mut harness = crate::app::harness::Harness::headless(dir.path()).await;
    let side = rc_engine::PanelId::Left;
    harness.app.drive_bar.line.breadcrumbs = true;
    harness.send(crate::app::Message::EditPath(side)).await;
    assert!(harness.app.prompt.is_some(), "the path prompt is open");
    let open = harness.app.drawn_of(side);
    assert_eq!((open.bar, open.info), (Bar::Prompt, true));
    harness.app.drive_bar.line.breadcrumbs = false;
    let open = harness.app.drawn_of(side);
    assert_eq!((open.bar, open.info), (Bar::Prompt, false));
}

/// The path prompt replaces the folders; the info line stays with the breadcrumb header only.
#[test]
fn the_prompt_keeps_the_info_line_of_the_breadcrumb_header() {
    let open = drawn(true, Header::Crumbs);
    assert_eq!((open.bar, open.info), (Bar::Prompt, true));
    let open = drawn(true, Header::Plain);
    assert_eq!((open.bar, open.info), (Bar::Prompt, false));
    let closed = drawn(false, Header::Crumbs);
    assert_eq!(
        (closed.bar, closed.info),
        (Bar::Header(Header::Crumbs), true)
    );
    let closed = drawn(false, Header::Plain);
    assert_eq!(
        (closed.bar, closed.info),
        (Bar::Header(Header::Plain), false)
    );
}

/// A listing still arriving is reported as reading, with the entries so far.
#[tokio::test]
async fn a_partial_listing_is_reading_not_counted() {
    let dir = crate::app::harness::tree(&[("a.txt", "x"), ("b.txt", "x")]);
    let mut harness = crate::app::harness::Harness::headless(dir.path()).await;
    let side = rc_engine::PanelId::Left;
    assert!(!harness.app.path_info(side).reading);
    harness.app.pane_mut(side).state.listing = Some(7);
    let info = harness.app.path_info(side);
    assert!(info.reading);
    assert_eq!(info.items, 2);
}

/// A folder of a plugin's tree is written `<scheme>:///...` with every folder a click goes to
/// (RC-120-41); the scheme is the drive bar's, and a tree without its entry still has a name.
#[tokio::test]
async fn a_plugins_tree_is_written_with_its_scheme() {
    use rc_engine::{Drive, DriveGroup, DriveKind, DriveState, VfsPath};
    use rc_vfs::BackendId;

    use crate::app::{Message, drive_bar::DriveMessage, harness::Harness};

    const PLUGIN: &str = "019d0000-0000-7000-8000-0000000000f1";
    let at = |path: &str| VfsPath {
        backend: BackendId::Plugin {
            plugin: PLUGIN.into(),
            connection_id: None,
        },
        path: path.into(),
    };
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = Harness::headless(root.path()).await;
    assert_eq!(harness.app.location_text(&at("/a")), "plugin:///a");
    let tree = Drive {
        id: format!("plugin:{PLUGIN}"),
        group: DriveGroup::Plugins,
        kind: DriveKind::Plugin,
        label: "Demo".to_owned(),
        root: Some(at("/")),
        state: DriveState::Unknown,
        volume: None,
        space: None,
        folder: Vec::new(),
        favourite: false,
        folder_buttons: Vec::new(),
        terminal: false,
        remote: Some("demo:///".to_owned()),
    };
    harness
        .send(Message::Drive(DriveMessage::Listed(Ok(vec![tree]))))
        .await;
    assert_eq!(harness.app.location_text(&at("/")), "demo:///");
    assert_eq!(harness.app.location_text(&at("/a/My b")), "demo:///a/My b");
    let prefix = harness.app.remote_prefix(&at("/a")).expect("a prefix");
    let crumbs = remote_breadcrumb(&prefix, Path::new("/a/b"));
    assert_eq!(
        crumbs,
        [
            ("demo:///".to_owned(), PathBuf::from("/")),
            ("a".to_owned(), PathBuf::from("/a")),
            ("b".to_owned(), PathBuf::from("/a/b")),
        ]
    );
}

/// A plugin's connection is shown by its name, as a server is (RC-130-09); what is typed or copied
/// carries the id, which the engine takes back.
#[tokio::test]
async fn a_plugins_connection_is_shown_by_its_name_and_written_by_its_id() {
    use rc_engine::{Drive, DriveGroup, DriveKind, DriveState, VfsPath};
    use rc_vfs::BackendId;

    use crate::app::{Message, drive_bar::DriveMessage, harness::Harness};

    let at = |connection: i64, path: &str| VfsPath {
        backend: BackendId::Plugin {
            plugin: "019d0000-0000-7000-8000-0000000000f1".into(),
            connection_id: Some(connection),
        },
        path: path.into(),
    };
    let drive = |connection: i64, name: &str| Drive {
        id: format!("plugin:019d0000-0000-7000-8000-0000000000f1:{connection}"),
        group: DriveGroup::Plugins,
        kind: DriveKind::Plugin,
        label: name.to_owned(),
        root: Some(at(connection, "/")),
        state: DriveState::Unknown,
        volume: None,
        space: None,
        folder: Vec::new(),
        favourite: false,
        folder_buttons: Vec::new(),
        terminal: false,
        remote: Some(format!("store://{connection}/")),
    };
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = Harness::headless(root.path()).await;
    harness
        .send(Message::Drive(DriveMessage::Listed(Ok(vec![
            drive(4, "Photos"),
            drive(5, "Videos"),
        ]))))
        .await;
    assert_eq!(harness.app.location_text(&at(5, "/a/b")), "store://5/a/b");
    let prefix = harness.app.remote_prefix(&at(5, "/a"));
    assert_eq!(prefix.as_deref(), Some("store://Videos"));
    // One the bar has no entry for yet, just opened from a folder of the manager, is asked for.
    let panel = harness.app.active;
    harness.app.pane_mut(panel).state.path = at(4, "/a");
    assert!(harness.app.plugin_drive_wanted(panel).is_empty());
    harness.app.pane_mut(panel).state.path = at(9, "/a");
    assert!(!harness.app.plugin_drive_wanted(panel).is_empty());
}
