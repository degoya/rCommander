use rc_vfs::VfsPath;

use super::{chosen, location, path_key, same_place};
use crate::{
    Engine, EngineEvent, PanelId,
    import::{
        total_commander::{TcMenuItem, TcMenuKind, TcTab},
        total_commander_report::{TcRowStatus, TcTabsMode},
    },
    read_guard, test_support,
};

#[test]
fn a_row_is_chosen_by_its_key_or_by_default() {
    let only = vec!["menu1".to_owned(), "left2".to_owned()];
    assert!(chosen("menu1", Some(&only), false));
    assert!(!chosen("menu3", Some(&only), true));
    assert!(chosen("menu3", None, true));
    assert!(!chosen("left0", None, false));
}

#[test]
fn places_compare_as_folders_and_names_without_case() {
    let stored = location("C:\\Work").expect("encodes");
    assert_eq!(
        serde_json::from_str::<VfsPath>(&stored).expect("decodes"),
        VfsPath::local("C:\\Work")
    );
    assert!(same_place(Some(&stored), Some("C:\\Work")));
    assert!(!same_place(Some(&stored), Some("C:\\Other")));
    assert!(!same_place(Some(&stored), None));
    assert!(same_place(None, None));
    assert_eq!(
        path_key(&["Projects".to_owned(), "RC".to_owned()]),
        vec!["projects".to_owned(), "rc".to_owned()]
    );
}

const SHARE: &str = r"\\files.example\team\docs";

fn entry(index: usize, path: &str, target: Option<&str>) -> TcMenuItem {
    TcMenuItem {
        index,
        name: format!("Entry {index}"),
        folders: Vec::new(),
        kind: TcMenuKind::Entry {
            path: path.to_owned(),
            target: target.map(str::to_owned),
        },
    }
}

fn tab(position: usize, path: &str) -> TcTab {
    TcTab {
        panel: PanelId::Left,
        position,
        path: Ok(path.to_owned()),
        caption: None,
        locked: false,
        active: position == 0,
    }
}

fn network_skipped() -> TcRowStatus {
    TcRowStatus::Skipped {
        reason: "network_path".to_owned(),
    }
}

async fn hotlist(engine: &Engine, items: &[TcMenuItem]) -> Vec<TcRowStatus> {
    engine
        .import_tc_hotlist(items, None, true)
        .await
        .expect("planned")
        .into_iter()
        .map(|row| row.status)
        .collect()
}

/// RC-110-58: an agent's import skips a menu entry whose folder or other panel's folder is on
/// another machine's share and a tab on one, without asking whether it exists; a local folder
/// and a WSL distribution's share stay as they were.
#[tokio::test]
async fn an_agent_s_import_skips_shares_without_asking_about_them() {
    let (root, engine) = test_support::engine_with_db(&[("work/", "")]).await;
    let work = root.path().join("work").display().to_string();
    let items = [
        entry(1, SHARE, None),
        entry(2, &work, Some(SHARE)),
        entry(3, r"\\?\UNC\files.example\team", None),
        entry(4, &work, None),
        entry(5, r"\\wsl.localhost\Ubuntu\home", None),
    ];
    let statuses = read_guard::as_mcp(hotlist(&engine, &items)).await;
    assert_eq!(
        statuses,
        [
            network_skipped(),
            network_skipped(),
            network_skipped(),
            TcRowStatus::New,
            TcRowStatus::New,
        ]
    );
    let tabs = [tab(0, SHARE), tab(1, &work)];
    // `only` names the share's tab too: a skipped row is never written.
    let only = vec!["left0".to_owned(), "left1".to_owned()];
    let rows =
        read_guard::as_mcp(engine.import_tc_tabs(&tabs, Some(&only), TcTabsMode::Append, false))
            .await
            .expect("imported");
    assert_eq!(rows[0].status, network_skipped());
    assert!(!rows[0].selected);
    assert_eq!(rows[1].status, TcRowStatus::Created);
    assert!(
        engine
            .tabs(PanelId::Left)
            .iter()
            .all(|open| open.path != VfsPath::local(SHARE))
    );
}

/// The person's import in the window takes a share as before (RC-050-09).
#[tokio::test]
async fn the_person_s_import_keeps_a_share() {
    let (_root, engine) = test_support::engine_with_db(&[]).await;
    let statuses = hotlist(&engine, &[entry(1, SHARE, Some(SHARE))]).await;
    assert_eq!(statuses, [TcRowStatus::New]);
}

/// RC-120-24: an entry whose folder or other panel's folder the hotlist cannot store (over
/// `hotlist.add`'s 8 KiB) is skipped as an invalid path, never written; the rest is taken.
#[tokio::test]
async fn an_entry_too_long_for_the_hotlist_is_skipped() {
    let (root, engine) = test_support::engine_with_db(&[("work/", "")]).await;
    let work = root.path().join("work").display().to_string();
    let long = format!(r"C:\{}", "\u{4e2d}".repeat(3000));
    let items = [
        entry(1, &long, None),
        entry(2, &work, Some(&long)),
        entry(3, &work, None),
    ];
    let invalid = TcRowStatus::Skipped {
        reason: "invalid_path".to_owned(),
    };
    assert_eq!(
        hotlist(&engine, &items).await,
        [invalid.clone(), invalid, TcRowStatus::New]
    );
    let written = engine
        .import_tc_hotlist(&items, None, false)
        .await
        .expect("imported");
    assert_eq!(written[2].status, TcRowStatus::Created);
    let stored = engine.db().expect("db").hotlist().await.expect("read");
    assert_eq!(
        stored.iter().filter(|item| !item.is_folder()).count(),
        1,
        "only the short entry"
    );
}

/// RC-130-81: an import that fails in the middle still announces the entries it wrote.
#[tokio::test]
async fn a_failed_import_announces_what_it_wrote() {
    let (root, engine) = test_support::engine_with_db(&[("work/", "")]).await;
    let work = root.path().join("work").display().to_string();
    // The hotlist takes no blank name.
    let nameless = TcMenuItem {
        name: " ".to_owned(),
        ..entry(2, &work, None)
    };
    let mut events = engine.subscribe();
    engine
        .import_tc_hotlist(&[entry(1, &work, None), nameless], None, false)
        .await
        .expect_err("the second entry is refused");
    let stored = engine.db().expect("db").hotlist().await.expect("read");
    assert_eq!(
        stored.iter().filter(|item| !item.is_folder()).count(),
        1,
        "the first entry stays"
    );
    assert_eq!(events.try_recv().ok(), Some(EngineEvent::HotlistChanged));
}

/// RC-130-44: a tab renamed in Total Commander has its name after the import, added or taking the
/// panel's tabs' place; a name longer than a tab takes leaves the folder's.
#[tokio::test]
async fn an_imported_tab_keeps_its_name() {
    for mode in [TcTabsMode::Append, TcTabsMode::Replace] {
        let (root, engine) =
            test_support::engine_with_db(&[("work/", ""), ("plain/", ""), ("long/", "")]).await;
        let named = |position: usize, folder: &str, caption: Option<String>| {
            let path = root.path().join(folder).display().to_string();
            TcTab {
                caption,
                ..tab(position, &path)
            }
        };
        let tabs = [
            named(0, "work", Some("Customer A".to_owned())),
            named(1, "plain", None),
            named(2, "long", Some("x".repeat(65))),
        ];
        engine
            .import_tc_tabs(&tabs, None, mode, false)
            .await
            .expect("imported");
        let shown: Vec<(String, bool)> = engine
            .tabs(PanelId::Left)
            .into_iter()
            .map(|open| (open.title, open.renamed))
            .collect();
        let imported = &shown[shown.len() - tabs.len()..];
        assert_eq!(
            imported,
            [
                ("Customer A".to_owned(), true),
                ("plain".to_owned(), false),
                ("long".to_owned(), false),
            ],
            "{mode:?}"
        );
    }
}
