use rc_engine::{Drive, DriveGroup, DriveKind, DriveState, PanelId, VfsPath};

use std::path::PathBuf;

use super::{DriveMenu, MenuLine, Scope, lines};
use crate::app::drive_bar::actions::DriveAction;
use crate::app::drive_bar::places::Place;

fn entry(id: &str, group: DriveGroup, label: &str) -> Drive {
    Drive {
        id: id.to_owned(),
        group,
        kind: DriveKind::Fixed,
        label: label.to_owned(),
        root: Some(VfsPath::local(format!("/{label}"))),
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

/// `C:`, `D:`, then the distributions `Debian` and `Ubuntu`, then the server `web`.
fn drives() -> Vec<Drive> {
    vec![
        entry("C:", DriveGroup::Drives, "C:"),
        entry("D:", DriveGroup::Drives, "D:"),
        entry("wsl:Debian", DriveGroup::Wsl, "Debian"),
        entry("wsl:Ubuntu", DriveGroup::Wsl, "Ubuntu"),
        entry("server:1", DriveGroup::Servers, "web"),
    ]
}

fn menu(scope: Scope) -> DriveMenu {
    DriveMenu::scoped(PanelId::Left, scope, None)
}

/// An entry's line: its index among the drives, whether it stands in.
fn at(drive: usize, indent: bool) -> MenuLine<'static> {
    MenuLine::Entry { drive, indent }
}

/// The lines as drawn: each group and each folder of servers under a heading.
#[test]
fn the_full_menu_has_a_heading_for_each_group_and_folder() {
    let mut drives = drives();
    for id in ["server:2", "server:3"] {
        let mut server = entry(id, DriveGroup::Servers, id);
        server.folder = vec!["Work".to_owned()];
        drives.push(server);
    }
    let work = ["Work".to_owned()];
    assert_eq!(
        lines(&drives, &menu(Scope::All)),
        [
            MenuLine::Group(DriveGroup::Drives),
            at(0, false),
            at(1, false),
            MenuLine::Group(DriveGroup::Wsl),
            at(2, false),
            at(3, false),
            MenuLine::Group(DriveGroup::Servers),
            at(4, false),
            MenuLine::Folder(&work),
            at(5, true),
            at(6, true),
        ]
    );
    assert!(lines(&[], &menu(Scope::All)).is_empty());
}

/// The network drive actions stand under the drives, under their own heading.
#[test]
fn the_actions_follow_the_drives() {
    let mut menu = menu(Scope::All);
    menu.actions = vec![DriveAction::MapNetwork, DriveAction::UnmapNetwork];
    let drives = drives();
    let drawn = lines(&drives, &menu);
    assert_eq!(
        drawn[drawn.len() - 3..],
        [
            MenuLine::Actions,
            MenuLine::Action(DriveAction::MapNetwork),
            MenuLine::Action(DriveAction::UnmapNetwork),
        ]
    );
}

/// The servers of a connection tree: `web` marked as a button of its own, `a` and `b` in the
/// folder `Work`, `c` in its subfolder `Staging`, `x` in the folder `Home`.
fn tree() -> Vec<Drive> {
    let mut drives = drives();
    for (id, folder) in [
        ("server:a", &["Work"][..]),
        ("server:b", &["Work"][..]),
        ("server:c", &["Work", "Staging"][..]),
        ("server:x", &["Home"][..]),
    ] {
        let mut server = entry(id, DriveGroup::Servers, id);
        server.folder = folder.iter().map(|name| (*name).to_owned()).collect();
        server.folder_buttons = vec![1];
        drives.push(server);
    }
    drives[4].favourite = true;
    drives
}

/// A folder's button lists its servers only: those right in it plain, a subfolder's under the
/// subfolder's heading, standing in; no group heading, no actions.
#[test]
fn a_folder_s_menu_lists_its_servers_and_its_subfolders_indented() {
    let drives = tree();
    let staging = ["Staging".to_owned()];
    let mut menu = menu(Scope::Folder(vec!["Work".into()]));
    menu.actions = vec![DriveAction::MapNetwork];
    assert_eq!(
        lines(&drives, &menu),
        [
            at(5, false),
            at(6, false),
            MenuLine::Folder(&staging),
            at(7, true),
        ]
    );
}

/// A marked subfolder's button (RC-100-63) lists the servers in it and below, nothing of its
/// parent; `»` heads it with its own name, not its path.
#[test]
fn a_subfolder_s_button_lists_only_its_own_servers() {
    let mut drives = tree();
    // `c` sits in Work / Staging, which is marked as well.
    drives[7].folder_buttons = vec![1, 2];
    let path = vec!["Work".to_owned(), "Staging".to_owned()];
    let own = menu(Scope::Folder(path));
    assert_eq!(lines(&drives, &own), [at(7, false)]);

    let staging = ["Staging".to_owned()];
    let items = crate::app::drive_bar::overflow::bar_items(&drives);
    let at_staging = items
        .iter()
        .position(|item| {
            matches!(item, crate::app::drive_bar::overflow::BarItem::Folder(path) if path.len() == 2)
        })
        .expect("a button for Work / Staging");
    let hidden = menu(Scope::Overflow(at_staging));
    assert_eq!(lines(&drives, &hidden)[0], MenuLine::Folder(&staging));
}

/// `»` lists the bar's items from the first hidden one on, in the bar's order: a drive plain, a
/// folder as a heading over all its servers.
#[test]
fn the_overflow_menu_lists_the_hidden_items_in_the_bar_s_order() {
    let drives = tree();
    // The bar: C, D, gap, Debian, Ubuntu, gap, web, Work, Home.
    let work = ["Work".to_owned()];
    let staging = ["Work".to_owned(), "Staging".to_owned()];
    let home = ["Home".to_owned()];
    assert_eq!(
        lines(&drives, &menu(Scope::Overflow(4))),
        [
            at(3, false),
            at(4, false),
            MenuLine::Folder(&work),
            at(5, true),
            at(6, true),
            MenuLine::Folder(&staging),
            at(7, true),
            MenuLine::Folder(&home),
            at(8, true),
        ]
    );
    assert!(
        lines(&drives, &menu(Scope::Overflow(9))).is_empty(),
        "nothing hidden"
    );
}

/// With `panels.favorites_places` the standard folders stand above the drives, in the full menu
/// only.
#[test]
fn the_standard_folders_come_first_under_their_heading() {
    let all = drives();
    let places = ["Desktop", "Documents"].map(|name| Place {
        name: name.to_owned(),
        path: PathBuf::from("/home/ann").join(name),
        symbol: "x",
    });
    let mut full = menu(Scope::All);
    full.places = places.to_vec();
    assert_eq!(
        lines(&all, &full)[..5],
        [
            MenuLine::Favorites,
            MenuLine::Place(0),
            MenuLine::Place(1),
            MenuLine::Group(DriveGroup::Drives),
            at(0, false),
        ]
    );
    let mut hidden = menu(Scope::Overflow(0));
    hidden.places = places.to_vec();
    assert!(!lines(&all, &hidden).contains(&MenuLine::Favorites));
}
