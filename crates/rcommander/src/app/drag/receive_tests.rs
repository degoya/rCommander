//! Virtual files through `apply` with a rebuilt source: read beside the window, then moved into
//! the folder of the drop by the queue.

use std::{fs, path::Path, sync::mpsc, time::Duration};

use rc_engine::JobState;
use tempfile::TempDir;

use super::*;
use crate::{
    app::harness::Harness,
    platform::virtual_files::tests::{Fake, Gives, file, folder},
};

/// A window, and the thread it reads on: the harness runs no task, so the tests carry the thread's
/// answer to the window.
struct Window {
    harness: Harness,
    read: Option<(u64, Answer)>,
}

/// The left panel on `root`, the right one on `root/out`.
async fn setup() -> (TempDir, Window) {
    let root = tempfile::tempdir().expect("temp dir");
    let out = root.path().join("out");
    fs::create_dir(&out).expect("mkdir");
    let harness = Harness::open(root.path(), &out).await;
    let read = None;
    (root, Window { harness, read })
}

impl Window {
    /// A drop of `source` on the window's right half (`across` 0.8) or left one.
    async fn drop_on(&mut self, source: &Arc<Fake>, across: f32) {
        let offered = Offered::new(Arc::clone(source));
        self.harness.app.drag.receiving.offered = Some(offered);
        let place = Pointer {
            across,
            down: 0.5,
            shift: false,
        };
        self.harness
            .send(send(ReceiveMsg::Placed(Some(place))))
            .await;
        // The first transfer waits for the session's folder.
        if self.harness.app.drag.temp.session().is_none() {
            let left = self.harness.app.pane(PanelId::Left).state.path.path.clone();
            let session = temp::make_session(&left).expect("session");
            self.harness.app.drag.temp.set_session(session);
            self.read = self.harness.app.begin_reading();
            assert!(self.read.is_some(), "it reads");
        }
    }

    /// Lets the window work until `done` says so.
    async fn until(&mut self, done: impl Fn(&App) -> bool) {
        for _ in 0..500 {
            self.harness.settle().await;
            let answer = self.read.as_mut().map(|(_, answer)| answer.try_recv());
            if let Some(Ok(Some(result))) = answer {
                let (number, _) = self.read.take().expect("a transfer");
                self.harness
                    .send(send(ReceiveMsg::Read(number, result)))
                    .await;
            }
            if done(&self.harness.app) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("not in time");
    }
}

fn idle(app: &App) -> bool {
    let jobs = app.engine().ops().jobs();
    app.drag.receiving.now.is_none() && jobs.iter().all(|job| job.state == JobState::Completed)
}

/// What the transfers left in the session's temporary folder.
fn left_over(harness: &Harness) -> usize {
    let session = harness.app.drag.temp.session().expect("a session folder");
    fs::read_dir(session)
        .expect("read")
        .flatten()
        .map(|folder| fs::read_dir(folder.path()).map_or(0, Iterator::count))
        .sum()
}

#[tokio::test]
async fn dropped_files_and_folders_land_in_the_panel_under_the_pointer() {
    let (root, mut window) = setup().await;
    let source = Arc::new(Fake::of(&[
        (folder("dir"), b""),
        (file("dir\\b.txt", 2), b"bb"),
        (file("a.txt", 1), b"a"),
        (file("..\\evil.txt", 1), b"e"),
    ]));
    window.drop_on(&source, 0.8).await;
    window
        .until(|app| idle(app) && !app.engine().ops().jobs().is_empty())
        .await;
    let out = root.path().join("out");
    assert_eq!(fs::read(out.join("a.txt")).expect("a"), b"a");
    assert_eq!(fs::read(out.join("dir").join("b.txt")).expect("b"), b"bb");
    assert!(!root.path().join("evil.txt").exists() && !out.join("evil.txt").exists());
    assert_eq!(window.harness.app.info, Some(t!("drop.refused", count = 1)));
    assert_eq!(*source.finished.lock().expect("finished"), [true]);
    assert_eq!(left_over(&window.harness), 0, "moved, not copied");
}

#[test]
fn what_is_not_known_to_be_ours_is_marked() {
    let id = |stated| mark_for(stated).map(|zone| zone.id);
    // This machine, the intranet, a trusted site.
    assert_eq!([0, 1, 2].map(|stated| id(Some(stated))), [None; 3]);
    assert_eq!(id(Some(3)), Some(3));
    assert_eq!(id(Some(4)), Some(4));
    for unknown in [None, Some(5), Some(1000), Some(u32::MAX)] {
        assert_eq!(id(unknown), Some(3), "{unknown:?}");
    }
}

#[tokio::test]
async fn a_mail_lands_in_the_panel_under_its_subject() {
    let (root, mut window) = setup().await;
    let mut fake = Fake::of(&[(file("RE: Offer?.msg", None), b"")]);
    fake.gives.insert(0, Gives::Mail(b"mail", 1));
    window.drop_on(&Arc::new(fake), 0.8).await;
    window
        .until(|app| idle(app) && !app.engine().ops().jobs().is_empty())
        .await;
    let landed = root.path().join("out").join("RE_ Offer_.msg");
    assert_eq!(fs::read(landed).expect("mail"), b"mail");
}

#[tokio::test]
async fn a_file_that_exists_is_asked_about() {
    let (root, mut window) = setup().await;
    fs::write(root.path().join("a.txt"), b"old").expect("write");
    let source = Arc::new(Fake::of(&[(file("a.txt", 3), b"new")]));
    window.drop_on(&source, 0.1).await;
    window
        .until(|app| app.file_ops.jobs.asking().is_some())
        .await;
    assert_eq!(fs::read(root.path().join("a.txt")).expect("a"), b"old");
}

#[tokio::test]
async fn the_files_go_to_the_folder_of_the_drop_when_the_panel_moved_on() {
    let (root, mut window) = setup().await;
    let (go, wait) = mpsc::channel();
    let mut fake = Fake::of(&[(file("a.txt", None), b"")]);
    fake.gives.insert(0, Gives::Slow(b"late".to_vec()));
    fake.hang = Some(wait).into();
    window.drop_on(&Arc::new(fake), 0.8).await;
    window
        .until(|app| {
            let now = app.drag.receiving.now.as_ref();
            now.is_some_and(|now| matches!(now.step, Step::Reading))
        })
        .await;
    let up = Command::Navigate {
        panel: Some(PanelId::Right),
        path: root.path().display().to_string(),
    };
    window
        .harness
        .app
        .engine()
        .dispatch(up)
        .await
        .expect("moved on");
    window.harness.settle().await;
    drop(go);
    window
        .until(|app| idle(app) && !app.engine().ops().jobs().is_empty())
        .await;
    assert_eq!(
        fs::read(root.path().join("out").join("a.txt")).expect("a"),
        b"late"
    );
    assert!(!root.path().join("a.txt").exists());
}

#[tokio::test]
async fn escape_stops_a_program_that_hangs_and_nothing_is_copied() {
    let (root, mut window) = setup().await;
    let (go, wait) = mpsc::channel::<()>();
    let mut fake = Fake::of(&[(file("a.txt", 1), b"a"), (file("b.txt", 1), b"b")]);
    fake.gives.insert(1, Gives::Hangs);
    fake.hang = Some(wait).into();
    let source = Arc::new(fake);
    window.drop_on(&source, 0.8).await;
    window
        .until(|app| {
            let now = app.drag.receiving.now.as_ref();
            now.is_some_and(|now| now.progress.now().0 == 1)
        })
        .await;
    // A second drop waits for no one: it is refused.
    let second = Arc::new(Fake::of(&[(file("c.txt", 1), b"c")]));
    window.drop_on(&second, 0.8).await;
    let right = window.harness.app.pane(PanelId::Right);
    assert_eq!(right.error.as_deref(), Some(t!("receive.busy")));

    window
        .harness
        .send(Message::Key(crate::app::escape::escape()))
        .await;
    assert!(window.harness.app.drag.receiving.now.is_none());
    assert_eq!(
        window.harness.app.info.as_deref(),
        Some(t!("receive.cancelled"))
    );
    drop(go);
    window
        .until(|_| !source.finished.lock().expect("finished").is_empty())
        .await;
    assert_eq!(*source.finished.lock().expect("finished"), [false]);
    assert_eq!(left_over(&window.harness), 0);
    assert!(window.harness.app.engine().ops().jobs().is_empty());
    let out = fs::read_dir(root.path().join("out")).expect("out");
    assert_eq!(out.count(), 0);
}

#[tokio::test]
async fn a_failed_file_is_named_and_nothing_is_copied() {
    let (_root, mut window) = setup().await;
    let source = Arc::new(Fake::of(&[(file("a.txt", 9), b"short")]));
    window.drop_on(&source, 0.8).await;
    window.until(idle).await;
    assert!(window.harness.app.engine().ops().jobs().is_empty());
    let right = window.harness.app.pane(PanelId::Right);
    assert_eq!(
        right.error,
        Some(t!(
            "receive.wrong_size",
            name = Path::new("a.txt").display()
        ))
    );
    assert_eq!(left_over(&window.harness), 0);
}

#[tokio::test]
async fn files_that_were_read_wait_for_an_open_dialog() {
    let (root, mut window) = setup().await;
    let (go, wait) = mpsc::channel::<()>();
    let mut fake = Fake::of(&[(file("a.txt", None), b"")]);
    fake.gives.insert(0, Gives::Slow(b"a".to_vec()));
    fake.hang = Some(wait).into();
    window.drop_on(&Arc::new(fake), 0.8).await;
    window
        .harness
        .app
        .ask_fetch(PanelId::Left, vec!["out".to_owned()]);
    drop(go);
    window
        .until(|app| {
            let now = app.drag.receiving.now.as_ref();
            now.is_some_and(|now| matches!(now.step, Step::Waiting(_)))
        })
        .await;
    assert!(window.harness.app.engine().ops().jobs().is_empty());
    window.harness.app.drag.question = None;
    window.harness.send(send(ReceiveMsg::Tick)).await;
    window
        .until(|app| idle(app) && !app.engine().ops().jobs().is_empty())
        .await;
    assert!(root.path().join("out").join("a.txt").exists());
}
