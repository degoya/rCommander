use std::{fs, path::Path, sync::Arc, time::Duration};

use rc_ops::{DEFAULT_LIST, JobOptions};
use rc_vfs::{ArchiveFormat, BackendId, VfsPath};
use tempfile::TempDir;
use tokio::sync::broadcast::Receiver;

use super::LastDirs;
use crate::{
    Command, DriveKind, Engine, EngineEvent, PanelId, PanelView, TabId,
    drives::fake::FakeDrives,
    tabs::requests::{LockTabRequest, OpenTabRequest, SelectTabRequest, TabRequest},
    test_support::{expect_drives, tree},
};

const LEFT: PanelId = PanelId::Left;
const RIGHT: PanelId = PanelId::Right;

/// What a drive may take to answer, and how far apart the two lists without it must lie.
const LIMIT: Duration = Duration::from_millis(250);

/// Three drives as folders: `C:` with `work/` and `other/`, both holding `a.txt`, the stick `E:`
/// with `photos/` and the share `N:` with `share/`.
struct Desk {
    root: TempDir,
    fake: Arc<FakeDrives>,
    engine: Engine,
}

impl Desk {
    /// The left panel on `left`, the right one on `c/other`; the drives are listed once.
    async fn open(left: &str) -> Self {
        let root = tree(&[
            ("c/work/a.txt", "of work"),
            ("c/other/", ""),
            ("e/photos/a.txt", "of the stick"),
            ("n/share/", ""),
        ]);
        let fake = FakeDrives::default()
            .with("C:", DriveKind::Fixed, root.path().join("c"))
            .with("E:", DriveKind::Removable, root.path().join("e"))
            .network("N:", root.path().join("n"), r"\\nas\share");
        let fake = Arc::new(fake);
        let engine = Engine::open_with(
            VfsPath::local(root.path().join(left)),
            VfsPath::local(root.path().join("c/other")),
            Arc::<FakeDrives>::clone(&fake),
            LIMIT,
        )
        .await
        .expect("engine");
        let desk = Self { root, fake, engine };
        desk.list().await;
        desk
    }

    fn at(&self, path: &str) -> VfsPath {
        VfsPath::local(self.root.path().join(path))
    }

    /// The drive bar's look.
    async fn list(&self) -> Vec<String> {
        let command = Command::ListDrives { refresh: false };
        let listed = self.run(command).await;
        expect_drives(listed)
            .into_iter()
            .map(|drive| drive.id)
            .collect()
    }

    /// Two looks of the drive bar, far enough apart.
    async fn look_twice(&self) {
        self.list().await;
        tokio::time::sleep(LIMIT + Duration::from_millis(20)).await;
        self.list().await;
    }

    /// The drive `id` at the folder `at` is pulled out.
    fn pull(&self, id: &str, at: &str) {
        self.fake.unplug(id);
        fs::remove_dir_all(self.root.path().join(at)).expect("remove");
    }

    async fn run(&self, command: Command) -> crate::Outcome {
        self.engine.dispatch(command).await.expect("runs")
    }

    async fn go(&self, panel: PanelId, to: &str) {
        self.run(Command::Navigate {
            panel: Some(panel),
            path: self.root.path().join(to).to_string_lossy().into_owned(),
        })
        .await;
    }

    async fn leave(&self, panel: PanelId) {
        self.run(Command::LeaveDrive { panel: Some(panel) }).await;
    }

    async fn open_tab(&self, path: &str) {
        self.run(Command::OpenTab(OpenTabRequest {
            panel: Some(LEFT),
            path: Some(self.root.path().join(path).to_string_lossy().into_owned()),
            ..OpenTabRequest::default()
        }))
        .await;
    }

    /// The left panel's tabs: their ids and folders, and which is shown.
    fn tabs(&self) -> Vec<(TabId, VfsPath, bool)> {
        let views = self.engine.tabs(LEFT).into_iter();
        views
            .map(|view| (view.id, view.path, view.active))
            .collect()
    }

    async fn lock(&self) {
        self.run(Command::LockTab(LockTabRequest {
            panel: Some(LEFT),
            tab: None,
            locked: Some(true),
        }))
        .await;
    }
}

/// The drives the panels were said to have left since the last look.
fn left_drives(events: &mut Receiver<EngineEvent>) -> Vec<(PanelId, String)> {
    let mut left = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let EngineEvent::DriveLeft { panel, drive } = event {
            left.push((panel, drive));
        }
    }
    left
}

#[tokio::test]
async fn a_panel_leaves_an_unplugged_drive_for_the_folder_it_showed_last() {
    let desk = Desk::open("c/work").await;
    desk.go(LEFT, "e/photos").await;
    let mut events = desk.engine.subscribe();
    assert!(!desk.engine.misses_drive());

    desk.pull("E:", "e");
    // Why it stayed until now: reading it again only fails.
    let reread = Command::Reread { panel: Some(LEFT) };
    assert!(desk.engine.dispatch(reread).await.is_err());
    assert_eq!(desk.engine.panel_path(LEFT), desk.at("e/photos"));

    assert!(!desk.list().await.contains(&"E:".to_owned()));
    assert!(desk.engine.misses_drive());
    assert_eq!(desk.engine.lost_panels().await, [], "one look is no proof");
    desk.look_twice().await;
    assert_eq!(desk.engine.lost_panels().await, [LEFT]);

    desk.leave(LEFT).await;
    desk.leave(RIGHT).await;
    assert_eq!(desk.engine.panel_path(LEFT), desk.at("c/work"));
    assert_eq!(desk.engine.panel_path(RIGHT), desk.at("c/other"));
    assert_eq!(left_drives(&mut events), [(LEFT, "E:".to_owned())]);
    assert!(!desk.engine.misses_drive());
}

#[tokio::test]
async fn both_panels_on_the_drive_leave_it() {
    let desk = Desk::open("c/work").await;
    desk.go(LEFT, "e/photos").await;
    desk.go(RIGHT, "e").await;
    desk.pull("E:", "e");
    desk.look_twice().await;
    assert_eq!(desk.engine.lost_panels().await, [LEFT, RIGHT]);
    desk.leave(LEFT).await;
    desk.leave(RIGHT).await;
    assert_eq!(desk.engine.panel_path(LEFT), desk.at("c/work"));
    assert_eq!(desk.engine.panel_path(RIGHT), desk.at("c/other"));
}

/// Folders that are gone themselves and folders on a share are passed over.
#[tokio::test]
async fn the_way_leads_to_a_folder_that_is_there_on_a_local_drive() {
    let desk = Desk::open("c/work").await;
    for folder in ["c/other", "n/share", "e/photos"] {
        desk.go(LEFT, folder).await;
    }
    fs::remove_dir_all(desk.root.path().join("c/other")).expect("remove");
    desk.pull("E:", "e");
    desk.look_twice().await;
    desk.leave(LEFT).await;
    assert_eq!(desk.engine.panel_path(LEFT), desk.at("c/work"));
}

#[tokio::test]
async fn without_a_folder_shown_before_it_is_the_home_folder() {
    let desk = Desk::open("e/photos").await;
    desk.pull("E:", "e");
    desk.look_twice().await;
    desk.leave(LEFT).await;
    let home = directories::BaseDirs::new().expect("a home folder");
    assert_eq!(
        desk.engine.panel_path(LEFT),
        VfsPath::local(home.home_dir())
    );
}

/// A drive that is on the list, a share, a drive back after a moment, a deleted folder: no panel
/// moves.
#[tokio::test]
async fn nothing_else_moves_a_panel() {
    // On the list, its folder not to be read.
    let desk = Desk::open("e/photos").await;
    fs::remove_dir_all(desk.root.path().join("e")).expect("remove");
    desk.look_twice().await;
    assert_eq!(desk.engine.lost_panels().await, []);
    // Gone for one look and back.
    desk.fake.unplug("E:");
    desk.list().await;
    desk.fake
        .plug("E:", DriveKind::Removable, desk.root.path().join("e"));
    desk.look_twice().await;
    assert_eq!(desk.engine.lost_panels().await, []);
    desk.leave(LEFT).await;
    assert_eq!(desk.engine.panel_path(LEFT), desk.at("e/photos"));

    let desk = Desk::open("n/share").await;
    desk.pull("N:", "n");
    desk.look_twice().await;
    assert_eq!(desk.engine.lost_panels().await, [], "a share");
    desk.leave(LEFT).await;
    assert_eq!(desk.engine.panel_path(LEFT), desk.at("n/share"));
}

/// An unmounted drive leaves its folder behind on Linux: empty, and no drive any more.
#[cfg(unix)]
#[tokio::test]
async fn the_empty_folder_of_an_unmounted_drive_is_left() {
    let desk = Desk::open("c/work").await;
    desk.go(LEFT, "e/photos").await;
    desk.fake.unplug("E:");
    fs::remove_dir_all(desk.root.path().join("e/photos")).expect("remove");
    desk.look_twice().await;
    assert_eq!(desk.engine.lost_panels().await, [LEFT]);
    desk.leave(LEFT).await;
    assert_eq!(desk.engine.panel_path(LEFT), desk.at("c/work"));
}

#[tokio::test]
async fn an_archive_on_the_drive_goes_with_it() {
    let desk = Desk::open("c/work").await;
    desk.go(LEFT, "e/photos").await;
    let inside = VfsPath {
        backend: BackendId::Archive {
            outer: Box::new(desk.at("e/photos/old.zip")),
            format: ArchiveFormat::Zip,
        },
        path: "/".into(),
    };
    desk.engine.state().panel_mut(LEFT).path = inside;
    desk.pull("E:", "e");
    desk.look_twice().await;
    assert_eq!(desk.engine.lost_panels().await, [LEFT]);
    desk.leave(LEFT).await;
    assert_eq!(desk.engine.panel_path(LEFT), desk.at("c/work"));
}

/// Its shell would get a `cd` typed: the panel leaves once it shows its files.
#[tokio::test]
async fn a_panel_that_shows_its_terminal_stays_until_it_shows_its_files() {
    let desk = Desk::open("c/work").await;
    desk.go(LEFT, "e/photos").await;
    desk.engine.state().panel_mut(LEFT).view = PanelView::Terminal;
    desk.pull("E:", "e");
    desk.look_twice().await;
    assert_eq!(desk.engine.lost_panels().await, []);
    desk.leave(LEFT).await;
    assert_eq!(desk.engine.panel_path(LEFT), desk.at("e/photos"));
    desk.engine.state().panel_mut(LEFT).view = PanelView::Files;
    assert_eq!(desk.engine.lost_panels().await, [LEFT]);
}

#[tokio::test]
async fn a_tab_behind_leaves_the_drive_when_it_is_selected() {
    let desk = Desk::open("c/work").await;
    desk.go(LEFT, "e/photos").await;
    desk.open_tab("c/other").await;
    desk.pull("E:", "e");
    desk.look_twice().await;
    assert_eq!(desk.engine.lost_panels().await, [], "nobody looks at it");
    let behind = desk.tabs()[0].clone();
    assert_eq!(behind.1, desk.at("e/photos"), "it keeps its folder");

    let mut events = desk.engine.subscribe();
    let select = SelectTabRequest {
        panel: Some(LEFT),
        tab: behind.0,
    };
    desk.run(Command::SelectTab(select)).await;
    assert_eq!(desk.engine.panel_path(LEFT), desk.at("c/work"));
    assert_eq!(left_drives(&mut events), [(LEFT, "E:".to_owned())]);
}

#[tokio::test]
async fn a_locked_tab_keeps_its_folder() {
    let desk = Desk::open("c/work").await;
    desk.go(LEFT, "e/photos").await;
    desk.lock().await;
    desk.pull("E:", "e");
    desk.look_twice().await;
    desk.leave(LEFT).await;
    let tabs = desk.tabs();
    assert_eq!(tabs.len(), 2);
    assert_eq!((&tabs[0].1, tabs[0].2), (&desk.at("e/photos"), false));
    assert_eq!((&tabs[1].1, tabs[1].2), (&desk.at("c/work"), true));

    // Selected, it answers why it does not show; the panel stays.
    let locked = tabs[0].0;
    let select = SelectTabRequest {
        panel: Some(LEFT),
        tab: locked,
    };
    let refused = desk.engine.dispatch(Command::SelectTab(select)).await;
    assert_eq!(refused.expect_err("no drive").code(), "drive_not_ready");
    assert_eq!(desk.engine.panel_path(LEFT), desk.at("c/work"));

    // The only other tab closes all the same: the folder opens beside the locked one.
    let close = TabRequest {
        panel: Some(LEFT),
        tab: None,
    };
    desk.run(Command::CloseTab(close)).await;
    let tabs = desk.tabs();
    assert_eq!(tabs.len(), 2);
    assert_eq!((tabs[0].0, &tabs[0].1), (locked, &desk.at("e/photos")));
    assert!(tabs[1].2);
}

/// A copy named before the panel left takes nothing from the folder it shows after.
#[tokio::test]
async fn a_job_keeps_the_paths_it_was_given() {
    let desk = Desk::open("c/work").await;
    desk.go(LEFT, "e/photos").await;
    desk.pull("E:", "e");
    desk.look_twice().await;
    let copy = Command::OpsCopyTo {
        panel: Some(LEFT),
        sources: vec!["a.txt".to_owned()],
        target: format!("{}/", desk.root.path().join("c/other").display()),
        options: JobOptions::default(),
        queue: Some(DEFAULT_LIST),
    };
    // Refused at once or failed in the queue: either way it is the stick's file.
    let _ = desk.engine.dispatch(copy).await;
    desk.leave(LEFT).await;
    assert_eq!(desk.engine.panel_path(LEFT), desk.at("c/work"));
    for job in desk.engine.ops().jobs() {
        let _ = desk.engine.ops().cancel(job.id);
        let ended = tokio::time::timeout(Duration::from_secs(10), desk.engine.ops().wait(job.id));
        ended.await.expect("in time").expect("known");
    }
    assert!(!desk.root.path().join("c/other/a.txt").exists());
}

#[test]
fn the_folders_per_drive_come_latest_first() {
    let mut dirs = LastDirs::default();
    for (drive, folder) in [("C:", "/c/1"), ("D:", "/d"), ("C:", "/c/2")] {
        dirs.insert(drive.to_owned(), VfsPath::local(Path::new(folder)));
    }
    let folders: Vec<&Path> = dirs.latest_first().map(|dir| dir.path.as_path()).collect();
    assert_eq!(folders, [Path::new("/c/2"), Path::new("/d")]);
    assert_eq!(dirs.get("D:"), Some(&VfsPath::local(Path::new("/d"))));
}

/// The system's own drives: a letter `subst` made goes as a stick does.
#[cfg(windows)]
mod letters {
    use std::{path::Path, process::Command as Process, time::Duration};

    use rc_process::NoConsoleWindow as _;
    use rc_vfs::VfsPath;

    use super::{LEFT, RIGHT};
    use crate::{Command, Engine, drives, test_support::tree};

    /// A drive letter for a folder, taken back when dropped.
    struct Subst(char);

    impl Subst {
        /// The first letter from the end that `subst` takes.
        fn on(folder: &Path) -> Self {
            let taken = drives::system().drives();
            let free = ('G'..='Z').rev().filter(|letter| {
                let id = format!("{letter}:");
                taken.iter().all(|drive| drive.id != id)
            });
            for letter in free {
                let made = Process::new("subst")
                    .arg(format!("{letter}:"))
                    .arg(folder)
                    .no_console_window()
                    .status();
                if made.is_ok_and(|status| status.success()) {
                    return Self(letter);
                }
            }
            panic!("no free drive letter");
        }
    }

    impl Drop for Subst {
        fn drop(&mut self) {
            let _ = Process::new("subst")
                .args([format!("{}:", self.0), "/D".to_owned()])
                .no_console_window()
                .status();
        }
    }

    async fn list(engine: &Engine) {
        engine
            .dispatch(Command::ListDrives { refresh: false })
            .await
            .expect("lists");
    }

    #[tokio::test]
    async fn a_letter_taken_away_sends_the_panel_back() {
        const APART: Duration = Duration::from_secs(1);
        let root = tree(&[("home/", ""), ("stick/photos/", "")]);
        let home = VfsPath::local(root.path().join("home"));
        let letter = Subst::on(&root.path().join("stick"));
        let engine = Engine::open_with(home.clone(), home.clone(), drives::system(), APART)
            .await
            .expect("engine");
        list(&engine).await;
        let photos = format!("{}:\\photos", letter.0);
        engine
            .dispatch(Command::Navigate {
                panel: Some(LEFT),
                path: photos,
            })
            .await
            .expect("shown");
        list(&engine).await;
        assert_eq!(engine.lost_panels().await, []);

        drop(letter);
        list(&engine).await;
        tokio::time::sleep(APART + Duration::from_millis(100)).await;
        list(&engine).await;
        assert_eq!(engine.lost_panels().await, [LEFT]);
        engine
            .dispatch(Command::LeaveDrive { panel: Some(LEFT) })
            .await
            .expect("left");
        assert_eq!(engine.panel_path(LEFT), home);
        assert_eq!(engine.panel_path(RIGHT), home);
    }
}
