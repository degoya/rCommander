//! F5 and F6 from a panel on another file system - an archive, a plugin's tree, a server - with a
//! folder of this computer in the other panel (RC-130-96): what the dialog offers is read by the
//! engine against the source's file system, so it has to name this computer.

use std::{
    fs,
    path::{MAIN_SEPARATOR, Path},
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

use rc_engine::{
    Command, CursorTarget, FileDialog, JobKind, JobSnapshot, JobState, PanelId, VfsPath,
    plugins::tree_testing::{FULL, FakeTree, at},
};
use rc_vfs::BackendId;
use tempfile::TempDir;

use super::{FileOpsMsg, dialog::KEEP_NAMES};
use crate::{
    app::{Message, harness::Harness},
    i18n::error_text,
};

/// The left panel in `place`, the cursor on `name`.
async fn show(harness: &mut Harness, place: &str, name: &str) {
    let engine = harness.app.engine().clone();
    let panel = Some(PanelId::Left);
    let navigate = Command::Navigate {
        panel,
        path: place.to_owned(),
    };
    engine.dispatch(navigate).await.expect("navigated");
    let cursor = Command::SetCursor {
        panel,
        target: CursorTarget::Name(name.to_owned()),
    };
    engine.dispatch(cursor).await.expect("cursor");
    harness.settle().await;
}

/// `root/tree.zip` open in the left panel, the cursor on its `hello.txt`; `root/out/` in the right.
async fn in_an_archive() -> (TempDir, Harness) {
    let root = tempfile::tempdir().expect("temp dir");
    let out = root.path().join("out");
    fs::create_dir(&out).expect("mkdir");
    let zip = root.path().join("tree.zip");
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../rc-vfs/tests/fixtures/archives/tree.zip");
    fs::copy(fixture, &zip).expect("the fixture");
    let mut harness = Harness::open(root.path(), &out).await;
    show(&mut harness, &zip.to_string_lossy(), "hello.txt").await;
    let shown = harness.app.engine().panel(PanelId::Left).path;
    assert!(matches!(shown.backend, BackendId::Archive { .. }));
    (root, harness)
}

/// `mem:///docs` with `a.txt` in the left panel, the cursor on it; the local folder `out` in the
/// right.
async fn in_a_tree(out: &Path) -> (Arc<FakeTree>, Harness) {
    let mut harness = Harness::open(out, out).await;
    let fake = FakeTree::planted(harness.app.engine(), FULL);
    fake.dir("/docs").file("/docs/a.txt", b"alpha").dir("/up");
    show(&mut harness, "mem:///docs", "a.txt").await;
    assert_eq!(
        harness.app.engine().panel(PanelId::Left).path,
        at("/docs"),
        "the tree is shown"
    );
    (fake, harness)
}

/// The text in the open dialog's field.
fn text(harness: &Harness) -> String {
    let dialog = harness.app.file_ops.dialog.as_ref().expect("the dialog");
    dialog.text.clone()
}

async fn write(harness: &mut Harness, text: String) {
    harness
        .send(Message::FileOps(FileOpsMsg::Input(text)))
        .await;
}

/// The newest job; panics with the refusal in the panel when OK started none.
fn job(harness: &Harness) -> JobSnapshot {
    let jobs = harness.app.engine().ops().jobs();
    jobs.last()
        .cloned()
        .unwrap_or_else(|| panic!("no job: {:?}", harness.app.pane(PanelId::Left).error))
}

fn target(job: &JobSnapshot) -> &VfsPath {
    match &job.kind {
        JobKind::Copy { target, .. }
        | JobKind::Move { target, .. }
        | JobKind::CopyAs { target, .. }
        | JobKind::MoveAs { target, .. } => target,
        other => panic!("a transfer, not {other:?}"),
    }
}

/// Waits until the newest job is over; it went through.
async fn completed(harness: &mut Harness) {
    let id = job(harness).id;
    let ops = harness.app.engine().ops();
    let done = tokio::time::timeout(Duration::from_secs(20), ops.wait(id))
        .await
        .expect("in time")
        .expect("known");
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    harness.settle().await;
}

#[tokio::test]
async fn f5_out_of_an_archive_copies_into_the_other_panels_folder() {
    let (root, mut harness) = in_an_archive().await;
    let out = root.path().join("out");
    harness.press("F5").await;
    harness.press("Enter").await;
    assert_eq!(target(&job(&harness)), &VfsPath::local(&out));
    completed(&mut harness).await;
    assert!(out.join("hello.txt").is_file());
}

#[tokio::test]
async fn f5_out_of_a_tree_copies_into_the_other_panels_folder() {
    let out = tempfile::tempdir().expect("temp dir");
    let (fake, mut harness) = in_a_tree(out.path()).await;
    harness.press("F5").await;
    harness.press("Enter").await;
    assert_eq!(target(&job(&harness)), &VfsPath::local(out.path()));
    completed(&mut harness).await;
    let copied = fs::read(out.path().join("a.txt")).expect("copied");
    assert_eq!(copied, b"alpha");
    assert!(fake.has("/docs/a.txt"), "F5 keeps the source");
}

/// The source goes only once its copy lies in the folder of this computer.
#[tokio::test]
async fn f6_out_of_a_tree_keeps_the_source_until_the_file_is_here() {
    let out = tempfile::tempdir().expect("temp dir");
    let (fake, mut harness) = in_a_tree(out.path()).await;
    fake.hangs.store(true, Ordering::SeqCst);
    harness.press("F6").await;
    harness.press("Enter").await;
    assert_eq!(target(&job(&harness)), &VfsPath::local(out.path()));
    let mut reading = false;
    for _ in 0..500 {
        reading = fake.calls().iter().any(|call| call.starts_with("read "));
        if reading {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(reading, "{:?}", fake.calls());
    assert!(fake.has("/docs/a.txt"), "removed before it was read");
    fake.hangs.store(false, Ordering::SeqCst);
    completed(&mut harness).await;
    let moved = fs::read(out.path().join("a.txt")).expect("moved");
    assert_eq!(moved, b"alpha");
    assert!(!fake.has("/docs/a.txt"), "F6 takes the source away");
}

/// Nothing moves out of an archive: the right folder is offered, and the refusal stays.
#[tokio::test]
async fn f6_out_of_an_archive_is_refused_as_before() {
    let (root, mut harness) = in_an_archive().await;
    harness.press("F6").await;
    harness.press("Enter").await;
    assert!(harness.app.engine().ops().jobs().is_empty());
    let refusal = harness.app.pane(PanelId::Left).error.clone();
    assert_eq!(refusal, Some(error_text("archive_read_only")));
    assert!(!root.path().join("out/hello.txt").exists());
}

/// A mask typed over the offered `*.*` renames into the same folder of this computer.
#[tokio::test]
async fn a_mask_typed_over_the_offered_one_keeps_the_folder() {
    let (root, mut harness) = in_an_archive().await;
    harness.press("F5").await;
    let offered = text(&harness);
    let folder = offered.strip_suffix(KEEP_NAMES).expect("the mask");
    write(&mut harness, format!("{folder}*.bak")).await;
    harness.press("Enter").await;
    let copy = root.path().join("out").join("hello.bak");
    assert_eq!(target(&job(&harness)), &VfsPath::local(&copy));
    completed(&mut harness).await;
    assert!(copy.is_file());
}

/// A path the person writes without a scheme stays on the file system of the source.
#[tokio::test]
async fn a_plain_path_typed_by_hand_stays_on_the_source() {
    let out = tempfile::tempdir().expect("temp dir");
    let (fake, mut harness) = in_a_tree(out.path()).await;
    harness.press("F5").await;
    write(&mut harness, "/up/".to_owned()).await;
    harness.press("Enter").await;
    assert_eq!(target(&job(&harness)), &at("/up"));
    completed(&mut harness).await;
    assert_eq!(fake.bytes("/up/a.txt").as_deref(), Some(&b"alpha"[..]));
}

/// Between two folders of this computer the path is offered as it always was.
#[tokio::test]
async fn between_local_folders_the_plain_path_is_offered() {
    let root = tempfile::tempdir().expect("temp dir");
    let out = root.path().join("50% #1");
    fs::create_dir(&out).expect("mkdir");
    fs::write(root.path().join("a.txt"), b"a").expect("write");
    let mut harness = Harness::open(root.path(), &out).await;
    show(&mut harness, ".", "a.txt").await;
    for keys in ["F5", "F6"] {
        harness.press(keys).await;
        let plain = format!("{}{MAIN_SEPARATOR}{KEEP_NAMES}", out.display());
        assert_eq!(text(&harness), plain, "{keys}");
        harness.press("Escape").await;
    }
}

/// What F5 and F6 offer in a left panel that shows `backend`, with `folder` in the right one, and
/// where the caret stands. No server is asked: the dialog reads the panels only.
async fn offered(backend: BackendId, folder: &str) -> Vec<(String, Option<(usize, usize)>)> {
    let root = tempfile::tempdir().expect("temp dir");
    fs::write(root.path().join("a.txt"), b"a").expect("write");
    let mut harness = Harness::open(root.path(), root.path()).await;
    show(&mut harness, ".", "a.txt").await;
    harness.app.pane_mut(PanelId::Left).state.path = VfsPath {
        backend,
        path: "/srv".into(),
    };
    harness.app.pane_mut(PanelId::Right).state.path = VfsPath::local(folder);
    let mut found = Vec::new();
    for kind in [FileDialog::Copy, FileDialog::Move] {
        harness.app.file_ops.dialog = None;
        // The effects would only focus the field.
        drop(harness.app.open_file_dialog(PanelId::Left, kind));
        let dialog = harness.app.file_ops.dialog.as_ref().expect("the dialog");
        found.push((dialog.text.clone(), dialog.selection()));
    }
    found
}

/// Every file system a panel shows that is not this computer's.
fn elsewhere() -> Vec<BackendId> {
    let sftp = |root| BackendId::Sftp {
        connection_id: 7,
        root,
    };
    vec![
        sftp(false),
        sftp(true),
        BackendId::Ftp { connection_id: 8 },
        BackendId::Device {
            device: "phone".to_owned(),
        },
        at("/").backend,
    ]
}

/// From every server, device and tree the offer names this computer, readable but for the three
/// characters an address needs, with the caret before the mask.
#[cfg(unix)]
#[tokio::test]
async fn a_folder_of_this_computer_is_offered_as_one() {
    let folders = [
        ("/", "file:///*.*"),
        ("/home/me/My files", "file:///home/me/My files/*.*"),
        ("/home/me/100% #1?", "file:///home/me/100%25 %231%3F/*.*"),
        ("/home/me/%41", "file:///home/me/%2541/*.*"),
        ("/home/m\u{fc}ller", "file:///home/m\u{fc}ller/*.*"),
    ];
    for backend in elsewhere() {
        for (folder, wanted) in folders {
            let caret = wanted.chars().count() - KEEP_NAMES.len();
            for (text, selection) in offered(backend.clone(), folder).await {
                assert_eq!(text, wanted, "{backend:?}");
                assert_eq!(selection, Some((caret, caret)), "{text}");
                let place = text.strip_suffix(KEEP_NAMES).expect("the mask");
                assert_eq!(
                    rc_engine::file_url::place(place),
                    Some(Ok(VfsPath::local(folder))),
                    "{text}"
                );
            }
        }
    }
}

/// On Windows a drive or a share already names this computer: the path stays as it was.
#[cfg(windows)]
#[tokio::test]
async fn a_folder_of_this_computer_is_offered_as_its_path() {
    let folders = [
        (r"C:\", r"C:\*.*"),
        (r"C:\Users\me\100% #1", r"C:\Users\me\100% #1\*.*"),
        (r"\\nas\share\x", r"\\nas\share\x\*.*"),
    ];
    for backend in elsewhere() {
        for (folder, wanted) in folders {
            for (text, _) in offered(backend.clone(), folder).await {
                assert_eq!(text, wanted, "{backend:?}");
            }
        }
    }
}

/// Folders whose names an address would read otherwise, through the whole way.
#[cfg(unix)]
#[tokio::test]
async fn a_copy_reaches_folders_with_unusual_names() {
    for name in ["100% a?b#c", "%41", " x ", "a&b;c", "back\\slash", "\u{fc}"] {
        let root = tempfile::tempdir().expect("temp dir");
        let out = root.path().join(name);
        fs::create_dir(&out).expect("mkdir");
        let (_fake, mut harness) = in_a_tree(&out).await;
        harness.press("F5").await;
        harness.press("Enter").await;
        assert_eq!(target(&job(&harness)), &VfsPath::local(&out), "{name}");
        completed(&mut harness).await;
        assert!(out.join("a.txt").is_file(), "{name}");
        let folders = fs::read_dir(root.path()).expect("listed").count();
        assert_eq!(folders, 1, "nothing beside {name}");
    }
}
