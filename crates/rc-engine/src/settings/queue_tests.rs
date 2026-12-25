//! The speed limit for servers as a setting (RC-130-83): its range, and the queue it reaches.

use rc_db::Db;
use serde_json::{Value, json};

use super::super::tests::engine_with;
use super::*;
use crate::{Command, EngineError};

const KIB: u64 = 1024;

async fn set(engine: &Engine, value: Value) -> Result<(), EngineError> {
    let command = Command::SetSetting {
        key: TRANSFER_SPEED_LIMIT_KEY.into(),
        value,
    };
    engine.dispatch(command).await.map(|_| ())
}

#[tokio::test]
async fn there_is_no_speed_limit_until_one_is_set() {
    let (_dir, engine) = engine_with(Db::open_in_memory().await.expect("db")).await;
    engine.ops().set_speed_limit(64 * KIB);
    engine.apply_transfer_settings().await;
    assert_eq!(engine.ops().speed_limit(), 0);
    let spec = setting(TRANSFER_SPEED_LIMIT_KEY).expect("a row");
    assert_eq!(spec.default_value(), json!(0));
    assert!(!spec.protected, "as its neighbours");
}

/// No transfer has to be submitted for it: the queue that runs has the limit once it is set.
#[tokio::test]
async fn a_speed_limit_reaches_the_running_queue_at_once() {
    let (_dir, engine) = engine_with(Db::open_in_memory().await.expect("db")).await;
    for kib in [512, 32, 1024 * 1024, 0] {
        set(&engine, json!(kib)).await.expect("stored");
        assert_eq!(engine.ops().speed_limit(), kib * KIB);
        engine.apply_transfer_settings().await;
        assert_eq!(engine.ops().speed_limit(), kib * KIB, "stored as well");
    }
}

#[tokio::test]
async fn a_limit_a_server_could_not_live_with_is_refused() {
    let (_dir, engine) = engine_with(Db::open_in_memory().await.expect("db")).await;
    set(&engine, json!(100)).await.expect("stored");
    for bad in [
        json!(1),
        json!(31),
        json!(1_048_577),
        json!(-1),
        json!("64"),
    ] {
        let refused = set(&engine, bad.clone()).await.expect_err("refused");
        assert_eq!(refused.code(), "setting_invalid", "{bad}");
    }
    assert_eq!(engine.ops().speed_limit(), 100 * KIB, "as it was");
}

/// The window shows the stored limit from the start, before any transfer reads the settings.
#[tokio::test]
async fn the_stored_limit_holds_from_the_start() {
    let db = Db::open_in_memory().await.expect("db");
    db.set(TRANSFER_SPEED_LIMIT_KEY, &200)
        .await
        .expect("stored");
    let (_dir, engine) = engine_with(db).await;
    engine
        .restore_transfers()
        .await
        .expect("nothing to restore");
    assert_eq!(engine.ops().speed_limit(), 200 * KIB);
}
