//! What the pictures of `pictures_tests.rs` show: the scenes, the folders and the drives.

use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use iced::{Point, Rectangle, Size, keyboard::Modifiers};
use rc_db::Db;
use rc_engine::{
    BarButton, BarItem, BarPlace, BarSpec, ButtonAction, ButtonBar, CommandKind, CommandRef, Drive,
    DriveGroup, DriveKind, DriveState, EngineEvent, HotlistEntry, ListMode, PanelId, TabId,
    VfsPath,
};

use crate::app::{
    Message,
    button_bar::{self, BarSettings, BbMsg, CtxMsg},
    connections,
    drag::DragMsg,
    drive_bar::DriveMessage,
    file_ops::FileOpsMsg,
    harness::Harness,
    settings::{Page, Tab, tabs},
    tabs::popup::Popup,
};

/// The main window after these keys, the cursor on a file first.
pub const SCENES: [(&str, &[&str]); 53] = [
    ("main", &[]),
    ("copy", &["F5"]),
    ("move", &["F6"]),
    ("new-folder", &["F7"]),
    ("delete", &["F8"]),
    ("delete-for-good", &["Shift+F8"]),
    ("rename", &["Shift+F6"]),
    ("new-file", &["Shift+F4"]),
    ("search", &["Alt+F7"]),
    ("pack", &["Alt+F5"]),
    ("multi-rename", &["Ctrl+M"]),
    ("properties", &["Alt+Enter"]),
    ("history", &["Alt+ArrowDown"]),
    ("connections", &["Ctrl+F"]),
    ("quick-connect", &["Ctrl+N"]),
    ("palette", &["Ctrl+Shift+P"]),
    ("queue", &["Ctrl+Shift+Q"]),
    ("mask", &["NumAdd"]),
    ("context-menu", &["Shift+F10"]),
    ("drive-menu", &["Alt+F1"]),
    ("quick-view", &["Ctrl+Q"]),
    ("synchronize", &["Alt+Shift+F2"]),
    ("tabs", &["Ctrl+T", "Ctrl+T"]),
    ("selected", &["Ctrl+A"]),
    ("brief", &["Ctrl+F1"]),
    ("thumbnails", &["Ctrl+Shift+F1"]),
    ("filter", &["Ctrl+F12"]),
    ("other-panel", &["Tab", "ArrowDown", "ArrowDown"]),
    ("quit", &["F10"]),
    ("menu-bar", &[]),
    ("menu-bar-letters", &[]),
    ("menu-bar-0", &[]),
    ("menu-bar-5", &[]),
    ("menu-bar-7", &[]),
    ("drive-context", &[]),
    ("bar-context", &[]),
    ("bar-context-sizes", &[]),
    ("buttons", &[]),
    ("buttons-flat", &[]),
    ("buttons-focus", &[]),
    ("buttons-sub", &[]),
    ("buttons-more", &[]),
    ("hotlist-menu", &[]),
    ("tab-list", &["Ctrl+T", "Ctrl+T", "Ctrl+Shift+A"]),
    ("tab-menu", &[]),
    ("drag-copy", &[]),
    ("drag-move", &[]),
    ("drag-nowhere", &[]),
    ("view-menu", &[]),
    ("close-all-tabs", &[]),
    ("tree", &["Ctrl+F"]),
    ("tree-rename", &["Ctrl+F", "ArrowDown", "F2"]),
    ("tree-new-folder", &["Ctrl+F", "ArrowDown", "F7"]),
];

/// A button of the bar that runs `command`.
fn button(kind: CommandKind, command: &str, tooltip: &str) -> BarItem {
    BarItem::Button(BarButton {
        action: ButtonAction::Command(CommandRef {
            kind,
            command: command.to_owned(),
            ..CommandRef::default()
        }),
        icon: None,
        tooltip: tooltip.to_owned(),
    })
}

/// A button bar and the bar its last button opens, for the scene `name`.
async fn buttons(harness: &mut Harness, name: &str) {
    let sub = |tooltip: &str| {
        BarItem::Button(BarButton {
            action: ButtonAction::SubBar(2),
            icon: None,
            tooltip: tooltip.to_owned(),
        })
    };
    let icon = |command: &str| button(CommandKind::Internal, command, "");
    let program = |tooltip: &str| button(CommandKind::Program, "/usr/bin/tool", tooltip);
    let mut items = vec![
        icon("view_full"),
        icon("view_brief"),
        BarItem::Separator,
        program("Editor"),
        program("A program with a very long name for a button"),
        sub("Tools"),
    ];
    if name == "buttons-more" {
        for _ in 0..30 {
            items.insert(0, program("Editor"));
        }
    }
    let last = items.len() - 1;
    let bar = |id, items| ButtonBar {
        id,
        name: format!("Bar {id}"),
        spec: BarSpec {
            items,
            ..BarSpec::default()
        },
    };
    let inner = vec![
        icon("view_brief"),
        program("Compare two folders"),
        BarItem::Separator,
        sub("More tools"),
    ];
    let settings = BarSettings {
        horizontal: true,
        vertical: name == "buttons",
        flat: name == "buttons-flat",
        horizontal_bar: 1,
        vertical_bar: 1,
        ..harness.app.button_bar.settings
    };
    let mut messages = vec![
        BbMsg::Bars(Ok(vec![bar(1, items), bar(2, inner)])),
        BbMsg::Settings(settings),
    ];
    if name == "buttons-sub" {
        messages.push(BbMsg::Press(BarPlace::Horizontal, last));
    }
    if name == "buttons-more" {
        messages.push(BbMsg::More(BarPlace::Horizontal, 20));
    }
    for message in messages {
        harness.send(button_bar::wrap(message)).await;
    }
    if name == "buttons-focus" {
        let bar = BarPlace::Horizontal;
        let focus = EngineEvent::ButtonBarFocus { bar };
        harness.send(Message::Engine(focus)).await;
    }
    if name == "buttons-sub" || name == "buttons-more" {
        let under = Rectangle::new(Point::new(300.0, 40.0), Size::new(30.0, 26.0));
        let anchored = BbMsg::Anchored(Some(under));
        harness.send(button_bar::wrap(anchored)).await;
    }
}

/// The open popup of a panel's tabs, for the scene `name` of one.
fn popup(harness: &mut Harness, name: &str) {
    let panel = PanelId::Left;
    let entry = |id, parent_id, name: &str, folder| HotlistEntry {
        id,
        parent_id,
        name: name.to_owned(),
        folder,
        path: None,
        target: None,
    };
    let hotlist = [
        entry(1, None, "Home", false),
        entry(2, None, "Work", true),
        entry(3, Some(2), "Projects", false),
        entry(4, Some(2), "Deep", true),
        entry(5, Some(4), "Archive", false),
    ];
    let key = |command: &str| (command == "tabs.close").then(|| "Ctrl+W".to_owned());
    harness.app.tabs.popup = Some(match name {
        "hotlist-menu" => Popup::hotlist(panel, &hotlist),
        "tab-menu" => Popup::tab_menu(panel, TabId(1), false, Some(false), false, key),
        "view-menu" => Popup::views(panel, &[], ListMode::Brief),
        "close-all-tabs" => Popup::close_all(panel),
        _ => return,
    });
}

fn drive(id: &str, group: DriveGroup, volume: Option<&str>) -> Drive {
    Drive {
        id: id.to_owned(),
        group,
        kind: DriveKind::Fixed,
        label: id.to_owned(),
        root: Some(VfsPath::local(format!("/{id}"))),
        state: DriveState::Ready,
        volume: volume.map(str::to_owned),
        space: None,
        folder: Vec::new(),
        favourite: false,
        folder_buttons: Vec::new(),
        terminal: false,
        remote: None,
    }
}

/// Folders with fixed names and times: nothing in a picture tells one run from the next.
pub fn folders(root: &Path) -> [PathBuf; 2] {
    // What a run that was stopped left behind.
    let _ = fs::remove_dir_all(root);
    let day =
        |days: u64| SystemTime::UNIX_EPOCH + Duration::from_secs(1_780_000_000 + days * 86_400);
    let left = [
        ("Documents/", 0),
        ("Pictures/", 0),
        (
            "a very long folder name that no column of this window can show in full/",
            0,
        ),
        ("budget 2026.ods", 48_213),
        ("letter.odt", 9_120),
        ("notes.md", 640),
        ("photo.jpg", 2_400_100),
        (
            "another long name with many words, for the ellipsis in the middle.tar.gz",
            77_000,
        ),
    ];
    let right = [("backup/", 0), ("letter.odt", 9_000), ("read me.txt", 90)];
    [("left", &left[..]), ("right", &right[..])].map(|(side, entries)| {
        let folder = root.join(side);
        fs::create_dir_all(&folder).expect("a folder");
        for (at, (name, size)) in (0..).zip(entries) {
            let path = folder.join(name);
            if name.ends_with('/') {
                fs::create_dir(&path).expect("a folder");
            } else {
                fs::write(&path, "word ".repeat(size / 5)).expect("a file");
            }
            let file = for_its_time(&path).expect("the entry");
            file.set_modified(day(at)).expect("its time");
        }
        folder
    })
}

/// A file or folder opened to set its time. Windows wants the right to write for that and, for a
/// folder, the flag that opens one at all; Linux and macOS open no folder for writing.
fn for_its_time(path: &Path) -> std::io::Result<File> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        File::options()
            .write(true)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)
    }
    #[cfg(not(windows))]
    File::open(path)
}

pub async fn opened(folders: &[PathBuf; 2]) -> (Harness, Db) {
    let db = Db::open_in_memory().await.expect("a database");
    let mut harness = Harness::open_on_db(&folders[0], &folders[1], db.clone()).await;
    harness.app.db = Some(db.clone());
    let drives = vec![
        drive("C:", DriveGroup::Drives, Some("System")),
        drive("D:", DriveGroup::Drives, Some("Data")),
        drive("Debian", DriveGroup::Wsl, None),
        drive("web", DriveGroup::Servers, None),
    ];
    let listed = DriveMessage::Listed(Ok(drives));
    harness.send(Message::Drive(listed)).await;
    harness.settle().await;
    (harness, db)
}

/// The context menu of a drive or of the button bar, for the scene `name` of one.
pub async fn context(harness: &mut Harness, name: &str) {
    if name.starts_with("buttons") {
        buttons(harness, name).await;
    }
    if name.starts_with("drag") {
        drag(harness, name).await;
    }
    popup(harness, name);
    let under = Rectangle::new(Point::new(120.0, 40.0), Size::new(30.0, 20.0));
    if name == "drive-context" {
        harness.app.drive_bar.network = true;
        for message in [
            DriveMessage::Context(PanelId::Left, "C:".to_owned()),
            DriveMessage::Anchored(Some(under)),
        ] {
            harness.send(Message::Drive(message)).await;
        }
    }
    if name.starts_with("bar-context") {
        let bar = ButtonBar {
            id: 1,
            name: "Bar".to_owned(),
            spec: BarSpec::default(),
        };
        let settings = BarSettings {
            horizontal: true,
            horizontal_bar: 1,
            ..harness.app.button_bar.settings
        };
        for message in [
            BbMsg::Bars(Ok(vec![bar])),
            BbMsg::Settings(settings),
            BbMsg::Context(BarPlace::Horizontal, None),
            BbMsg::Ctx(CtxMsg::Placed(Some(under.position()))),
        ] {
            harness.send(button_bar::wrap(message)).await;
        }
    }
}

/// A drag inside the window, with its sign at the pointer: one entry, or three with Shift held.
async fn drag(harness: &mut Harness, name: &str) {
    let shift = name == "drag-move";
    let (over, at) = match name {
        "drag-nowhere" => (PanelId::Left, Point::new(300.0, 420.0)),
        _ => (PanelId::Right, Point::new(760.0, 320.0)),
    };
    let names = ["letter.odt", "notes.md", "photo.jpg"];
    let names = &names[..if shift { 3 } else { 1 }];
    harness.app.drag.show(PanelId::Left, names);
    harness.send(Message::Drag(DragMsg::Moved(at))).await;
    harness.send(Message::Hover(over)).await;
    if shift {
        let held = FileOpsMsg::Modifiers(Modifiers::SHIFT);
        harness.send(Message::FileOps(held)).await;
    }
}

/// Every tab of every page of the settings, with its name.
pub fn settings_tabs() -> Vec<(String, Page, Option<Tab>)> {
    let of_page = |page: Page| match tabs::of(page) {
        tabs if tabs.is_empty() => vec![(format!("settings-{page:?}"), page, None)],
        tabs => tabs
            .into_iter()
            .map(|tab| {
                (
                    format!("settings-{page:?}-{}", tabs::name(tab)),
                    page,
                    Some(tab),
                )
            })
            .collect(),
    };
    Page::ALL.into_iter().flat_map(of_page).collect()
}

/// The connection manager's tree of the scene `name` of one, before the keys that follow Ctrl+F.
pub fn tree(harness: &mut Harness, name: &str) {
    if name.starts_with("tree")
        && let Some(manager) = &mut harness.app.connections
    {
        manager.tree = connections::tree_fixture::state();
    }
}
