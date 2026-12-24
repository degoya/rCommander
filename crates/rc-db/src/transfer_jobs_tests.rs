use crate::{Db, RETAINED_TABLES, RetentionLimits};

async fn db() -> Db {
    Db::open_in_memory().await.expect("open")
}

#[tokio::test]
async fn a_job_is_kept_marked_and_forgotten() {
    let db = db().await;
    assert!(db.transfers().await.expect("read").is_empty());
    let first = db.save_transfer("{\"op\":\"copy\"}").await.expect("save");
    let second = db.save_transfer("{\"op\":\"move\"}").await.expect("save");
    assert!(second > first);
    db.mark_transfer(first, "{\"size\":5}").await.expect("mark");
    let kept = db.transfers().await.expect("read");
    assert_eq!(kept.len(), 2);
    assert_eq!(kept[0].id, first);
    assert_eq!(kept[0].spec, "{\"op\":\"copy\"}");
    assert_eq!(kept[0].file.as_deref(), Some("{\"size\":5}"));
    assert_eq!(kept[1].file, None, "not marked yet");
    assert!(kept[0].recorded_at.ends_with('Z'));
    db.forget_transfer(first).await.expect("forget");
    let kept = db.transfers().await.expect("read");
    assert_eq!(kept.iter().map(|row| row.id).collect::<Vec<_>>(), [second]);
    // A row that is gone is neither marked nor forgotten twice by mistake.
    db.mark_transfer(first, "{}")
        .await
        .expect("mark a gone row");
    db.forget_transfer(first).await.expect("forget a gone row");
    assert_eq!(db.transfers().await.expect("read").len(), 1);
}

#[tokio::test]
async fn a_job_is_claimed_once() {
    let db = db().await;
    let id = db.save_transfer("{\"owner\":1}").await.expect("save");
    let claim = |to| db.claim_transfer(id, "{\"owner\":1}", to);
    assert!(claim("{\"owner\":2}").await.expect("claimed"));
    assert!(!claim("{\"owner\":3}").await.expect("too late"));
    assert_eq!(db.transfers().await.expect("read")[0].spec, "{\"owner\":2}");
    db.forget_transfer(id).await.expect("forget");
    assert!(!claim("{}").await.expect("a gone row"));
}

#[tokio::test]
async fn the_migration_refuses_what_is_not_json() {
    let db = db().await;
    assert!(db.save_transfer("not json").await.is_err());
    let id = db.save_transfer("{}").await.expect("save");
    assert!(db.mark_transfer(id, "{broken").await.is_err());
    assert_eq!(db.transfers().await.expect("read")[0].file, None);
}

/// Every job of a large selection waits in a row of its own: the sweep takes none of them, also
/// with the limit of 200 rows an earlier version could store (RC-130-35).
#[tokio::test]
async fn the_sweep_keeps_every_waiting_job_of_a_large_selection() {
    let db = db().await;
    for at in 0..1_000 {
        let spec = format!("{{\"at\":{at}}}");
        db.save_transfer(&spec).await.expect("save");
    }
    let defaults = db.retention_settings().await.expect("limits");
    db.prune(&defaults).await.expect("sweep");
    assert_eq!(db.transfers().await.expect("read").len(), 1_000);

    db.set("retention.transfer_jobs.max_rows", &200_u64)
        .await
        .expect("set");
    let stored = db.retention_settings().await.expect("limits");
    db.prune(&stored).await.expect("sweep");
    let kept = db.transfers().await.expect("read");
    assert_eq!(kept.len(), 1_000);
    assert_eq!(kept[0].spec, "{\"at\":0}", "the first to start is there");
}

#[test]
fn the_jobs_are_retained() {
    let table = RETAINED_TABLES
        .iter()
        .find(|table| table.table == "transfer_jobs")
        .expect("transfer_jobs is retained");
    assert_eq!(table.time_column, "recorded_at");
    assert_eq!(
        table.defaults,
        RetentionLimits {
            max_rows: 100_000,
            max_age_days: 30
        }
    );
}
