//! Which servers of `drives.list` open as a terminal (RC-120-56).

use std::{sync::Arc, time::Duration};

use rc_db::Db;
use rc_vfs::VfsPath;

use crate::test_support::expect_drives;
use crate::{
    Command, ConnectionDraft, ConnectionPatch, DefaultView, Drive, DriveGroup, Engine, Outcome,
    drives::fake::FakeDrives,
};

/// `drives.list` says which servers open as a terminal (RC-120-56): an SSH connection whose
/// "Opens as" is Terminal, also after it was changed; the field is left out of the JSON
/// otherwise.
#[tokio::test]
async fn a_server_says_whether_it_opens_as_a_terminal() {
    let root = tempfile::tempdir().expect("temp dir");
    let start = VfsPath::local(root.path());
    let drives = Arc::new(FakeDrives::default());
    let engine = Engine::open_with(start.clone(), start, drives, Duration::from_millis(100))
        .await
        .expect("engine");
    assert!(engine.attach_db(Db::open_in_memory().await.expect("db")));
    let create = |name: &str, default_view| Command::CreateConnection {
        folder_id: None,
        connection: ConnectionDraft {
            default_view,
            ..ConnectionDraft::new(name, "example.org")
        },
    };
    engine
        .dispatch(create("files", DefaultView::Files))
        .await
        .expect("connection");
    let shell = engine
        .dispatch(create("shell", DefaultView::Terminal))
        .await;
    let Ok(Outcome::Connection { connection: shell }) = shell else {
        panic!("a connection");
    };
    let flags = |drives: Vec<Drive>| -> Vec<(String, bool)> {
        drives
            .into_iter()
            .filter(|drive| drive.group == DriveGroup::Servers)
            .map(|drive| (drive.label, drive.terminal))
            .collect()
    };
    let list = || async {
        expect_drives(
            engine
                .dispatch(Command::ListDrives { refresh: false })
                .await
                .expect("lists"),
        )
    };
    let drives = list().await;
    let json = serde_json::to_value(&drives).expect("json");
    let of = |label: &str| {
        let all = json.as_array().expect("an array");
        all.iter()
            .find(|drive| drive["label"] == label)
            .expect("listed")
            .clone()
    };
    assert_eq!(of("shell")["terminal"], true);
    assert!(of("files").get("terminal").is_none(), "left out when false");
    assert_eq!(
        flags(drives),
        [("files".to_owned(), false), ("shell".to_owned(), true)]
    );

    engine
        .dispatch(Command::UpdateConnection {
            id: shell.id,
            patch: ConnectionPatch {
                default_view: Some(DefaultView::Files),
                ..ConnectionPatch::default()
            },
        })
        .await
        .expect("updated");
    assert_eq!(
        flags(list().await),
        [("files".to_owned(), false), ("shell".to_owned(), false)]
    );
}
