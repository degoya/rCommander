use sqlx::AssertSqlSafe;

use super::*;
use crate::{Db, HotlistError, NewHotlistItem, UserCommandStoreError};

/// The hotlist's level lookups and its subtree walk read `hotlist_parent`, an index on
/// `ifnull(parent_id, 0)`: a query that says `parent_id IS ?` or `parent_id = below.id` reads the
/// whole table instead (RC-120-32).
#[tokio::test]
async fn the_hotlist_queries_use_their_index() {
    let db = Db::open_in_memory().await.expect("open");
    let lookups = [
        (Tree::Hotlist.siblings(), 2),
        (Tree::Hotlist.next_place(), 1),
        (Tree::Hotlist.below(), 2),
    ];
    for (sql, arguments) in lookups {
        let mut query = sqlx::query_as::<_, (i64, i64, i64, String)>(AssertSqlSafe(format!(
            "EXPLAIN QUERY PLAN {sql}"
        )));
        for _ in 0..arguments {
            query = query.bind(1_i64);
        }
        let plan = query.fetch_all(db.readers()).await.expect("plan");
        assert!(
            plan.iter()
                .any(|(_, _, _, detail)| detail.contains("hotlist_parent")),
            "{sql}: {plan:?}"
        );
    }
}

/// Rows edited into a loop outside rCommander still end every walk: the folder above the loop is
/// as deep as the limit allows, so adding below it is refused instead of hanging.
#[tokio::test]
async fn a_loop_in_either_tree_ends_the_walk() {
    let db = Db::open_in_memory().await.expect("open");
    let mut ids = Vec::new();
    for name in ["A", "B"] {
        let added = db
            .add_hotlist(&NewHotlistItem {
                parent_id: ids.last().copied(),
                name,
                location: None,
                target: None,
            })
            .await
            .expect("add");
        ids.push(added.id);
    }
    let mut menu = Vec::new();
    for title in ["A", "B"] {
        let added = db
            .add_start_menu_item(
                menu.last().copied(),
                &crate::StartMenuRecord {
                    kind: "submenu".to_owned(),
                    title: title.to_owned(),
                    ..crate::StartMenuRecord::default()
                },
            )
            .await
            .expect("add");
        menu.push(added.id);
    }
    let mut writer = db.writer().await;
    sqlx::query("UPDATE hotlist SET parent_id = ? WHERE id = ?")
        .bind(ids[1])
        .bind(ids[0])
        .execute(&mut *writer)
        .await
        .expect("loop");
    sqlx::query("UPDATE start_menu_items SET parent_id = ? WHERE id = ?")
        .bind(menu[1])
        .bind(menu[0])
        .execute(&mut *writer)
        .await
        .expect("loop");

    let error = check_add::<HotlistError>(&mut writer, Tree::Hotlist, Some(ids[0]))
        .await
        .expect_err("too deep");
    assert!(
        matches!(error, HotlistError::TooDeep { max: 8 }),
        "{error:?}"
    );
    let error = check_add::<UserCommandStoreError>(&mut writer, Tree::StartMenu, Some(menu[0]))
        .await
        .expect_err("too deep");
    assert!(
        matches!(error, UserCommandStoreError::TooDeep { max: 8 }),
        "{error:?}"
    );
}
