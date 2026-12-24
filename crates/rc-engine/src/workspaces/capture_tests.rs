//! The tabs `workspaces.capture` leaves out, counted by reason (RC-130-73).

use rc_vfs::{ArchiveFormat, BackendId, VfsPath};
use serde_json::json;

use super::super::{LeftOut, MAX_TABS, WorkspaceId, WorkspacesOutcome};
use crate::{Command, Engine, Outcome, PanelId, test_support};

/// A folder on a plugin's drive.
fn plugin() -> VfsPath {
    VfsPath {
        backend: BackendId::Plugin {
            plugin: "sample".into(),
            connection_id: None,
        },
        path: "/box".into(),
    }
}

/// The top of a portable device.
fn device() -> VfsPath {
    VfsPath {
        backend: BackendId::Device {
            device: "phone".into(),
        },
        path: "/".into(),
    }
}

/// The inside of the archive file `outer`.
fn inside(outer: VfsPath) -> VfsPath {
    VfsPath {
        backend: BackendId::Archive {
            outer: Box::new(outer),
            format: ArchiveFormat::Zip,
        },
        path: "/".into(),
    }
}

/// `count` tabs on `path` after the tabs of `panel`, whose shown tab stays.
fn push(engine: &Engine, panel: PanelId, path: &VfsPath, count: usize) {
    let mut guard = engine.state();
    let state = &mut *guard;
    let (sort, mode) = (state.panel(panel).sort, state.panel(panel).mode);
    for _ in 0..count {
        let tab = state.tabs.new_tab(path.clone(), sort, mode);
        state.tabs.push(panel, tab);
    }
}

async fn capture(engine: &Engine, id: Option<WorkspaceId>) -> Outcome {
    let name = id.is_none().then(|| "Now".to_owned());
    engine
        .dispatch(Command::CaptureWorkspace { id, name })
        .await
        .expect("captured")
}

fn saved(outcome: &Outcome) -> (WorkspaceId, LeftOut) {
    match outcome {
        Outcome::Workspaces(outcome) => match **outcome {
            WorkspacesOutcome::Saved { id, left_out } => (id, left_out),
            ref other => panic!("saved, got {other:?}"),
        },
        other => panic!("a workspaces outcome, got {other:?}"),
    }
}

/// Both reasons in both panels, a new workspace and one written over: each tab counts once, one
/// that fits neither reason alone - no nameable drive, and after the 32nd - as unsupported.
#[tokio::test]
async fn left_out_tabs_are_counted_once_by_reason_over_both_panels() {
    let (root, engine) = test_support::engine_with_db(&[("a/", "")]).await;
    let local = VfsPath::local(root.path().join("a"));
    // Left: the shown tab, 2 unsupported, 31 that fill the panel, 3 over it, 1 unsupported after.
    push(&engine, PanelId::Left, &plugin(), 1);
    push(&engine, PanelId::Left, &device(), 1);
    push(&engine, PanelId::Left, &local, MAX_TABS - 1 + 3);
    push(&engine, PanelId::Left, &plugin(), 1);
    // Right: the shown tab, 1 unsupported, 31 that fill the panel, 2 over it.
    push(&engine, PanelId::Right, &device(), 1);
    push(&engine, PanelId::Right, &local, MAX_TABS - 1 + 2);
    let wanted = LeftOut {
        unsupported: 4,
        over_limit: 5,
    };
    let (id, left_out) = saved(&capture(&engine, None).await);
    assert_eq!(left_out, wanted, "a new workspace");
    let over = capture(&engine, Some(id)).await;
    assert_eq!(saved(&over), (id, wanted), "over a stored one");
    let told = serde_json::to_value(&over).expect("json");
    assert_eq!(
        told["left_out"],
        json!({ "unsupported": 4, "over_limit": 5 }),
        "{told}"
    );
    let spec = engine.read_workspace(id).await.expect("read").spec;
    for panel in PanelId::BOTH {
        assert_eq!(spec.panel(panel).tabs.len(), MAX_TABS);
    }
}

/// A full panel and a tab inside an archive leave nothing out, and the answer says no word of it;
/// an archive on a plugin's drive has no folder a workspace can name.
#[tokio::test]
async fn an_archive_is_its_folder_and_a_full_panel_is_whole() {
    let (root, engine) = test_support::engine_with_db(&[("a/", "")]).await;
    let archive = inside(VfsPath::local(root.path().join("a").join("x.zip")));
    push(&engine, PanelId::Left, &archive, MAX_TABS - 1);
    let whole = capture(&engine, None).await;
    let (id, left_out) = saved(&whole);
    assert!(left_out.is_empty(), "{left_out:?}");
    let told = serde_json::to_value(&whole).expect("json");
    assert_eq!(told.get("left_out"), None, "{told}");
    let read: WorkspacesOutcome =
        serde_json::from_value(json!({ "answer": "saved", "id": id })).expect("without the field");
    assert_eq!(read, WorkspacesOutcome::Saved { id, left_out });
    let spec = engine.read_workspace(id).await.expect("read").spec;
    assert_eq!(
        spec.left.tabs[1].location,
        VfsPath::local(root.path().join("a"))
    );

    let mut on_plugin = plugin();
    on_plugin.path = "/box/x.zip".into();
    push(&engine, PanelId::Right, &inside(on_plugin), 1);
    let (_, left_out) = saved(&capture(&engine, Some(id)).await);
    let wanted = LeftOut {
        unsupported: 1,
        over_limit: 0,
    };
    assert_eq!(left_out, wanted);
}

/// A panel none of whose tabs a workspace can name is still refused.
#[tokio::test]
async fn a_panel_without_a_nameable_tab_is_refused() {
    let (_root, engine) = test_support::engine_with_db(&[("a/", "")]).await;
    engine.state().panel_mut(PanelId::Right).path = plugin();
    let command = Command::CaptureWorkspace {
        id: None,
        name: Some("Now".into()),
    };
    let refused = engine.dispatch(command).await.expect_err("refused");
    assert_eq!(refused.code(), "workspace_tabs");
}
