use rc_engine::{BackendId, TabId, TabView, VfsPath};

use super::*;

fn tab(root: bool) -> TabView {
    TabView {
        id: TabId(1),
        title: "etc".to_owned(),
        path: VfsPath {
            backend: BackendId::Sftp {
                connection_id: 7,
                root,
            },
            path: "/etc".into(),
        },
        locked: false,
        renamed: false,
        active: true,
        unconnected: false,
    }
}

#[test]
fn only_roots_files_have_the_shield_and_its_words() {
    let font = theme::fonts::list();
    assert!(symbols::of_path(SHIELD).is_some(), "in the collection");
    let tokens = theme::tokens(true);
    assert!(shield(&tab(true), font, tokens).is_some());
    assert!(shield(&tab(false), font, tokens).is_none());
    assert_eq!(tip(&tab(false), None), None);
    assert_eq!(tip(&tab(true), None).as_deref(), Some("Files as root"));
    let long = tip(&tab(true), Some("/etc/long".to_owned()));
    assert_eq!(long.as_deref(), Some("Files as root: /etc/long"));
}

#[test]
fn a_refused_folder_is_offered_and_nothing_else() {
    let navigate = Command::Navigate {
        panel: None,
        path: "sftp://box/root".to_owned(),
    };
    let refused = rc_engine::EngineError::Vfs(rc_vfs::VfsError::PermissionDenied {
        path: "/root".into(),
    });
    assert_eq!(
        refused_folder(&navigate, &refused).as_deref(),
        Some("/root")
    );
    let gone = rc_engine::EngineError::Vfs(rc_vfs::VfsError::NotFound {
        path: "/root".into(),
    });
    assert_eq!(refused_folder(&navigate, &gone), None);
    let refresh = Command::Refresh { panel: None };
    assert_eq!(refused_folder(&refresh, &refused), None);
}
