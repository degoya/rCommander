use super::{SecretSourceAccess, SourceAccessError};
use crate::{Db, SECRET_COLUMNS};

const PLUGIN: &str = "019d0000-0000-7000-8000-0000000000b1";
const OTHER: &str = "019d0000-0000-7000-8000-0000000000b2";
const KEY: &str = "bWFkZS11cC1wdWJsaWMta2V5LW9uZS1vbmUtb25lLTE=";
const ADDRESS: &str = "https://vault.example.net/";

async fn with_access() -> Db {
    let db = Db::open_in_memory().await.expect("open");
    db.save_secret_source_access(PLUGIN, KEY, ADDRESS, true)
        .await
        .expect("saved");
    store(&db, ADDRESS, "token").await.expect("stored");
    db
}

async fn store(db: &Db, address: &str, slot: &str) -> Result<(), SourceAccessError> {
    db.store_secret_source_access_secret(PLUGIN, address, slot, |row| {
        Ok::<_, ()>(format!("sealed for {row}").into_bytes())
    })
    .await
    .map(|sealed| sealed.expect("sealed"))
}

async fn access(db: &Db, plugin: &str) -> Option<SecretSourceAccess> {
    db.secret_source_access(plugin).await.expect("read")
}

async fn values(db: &Db) -> u64 {
    db.stored_secrets(SECRET_COLUMNS).await.expect("count")
}

#[tokio::test]
async fn an_access_is_kept_with_the_slots_it_holds() {
    let db = with_access().await;
    assert_eq!(
        access(&db, PLUGIN).await,
        Some(SecretSourceAccess {
            plugin_id: PLUGIN.to_owned(),
            plugin_key: KEY.to_owned(),
            address: ADDRESS.to_owned(),
            approved: true,
            slots: vec!["token".to_owned()],
        })
    );
    let (read, sealed) = db
        .sealed_secret_source_access(PLUGIN)
        .await
        .expect("read")
        .expect("an access");
    assert_eq!(Some(read), access(&db, PLUGIN).await);
    let [value] = sealed.as_slice() else {
        panic!("one value");
    };
    assert_eq!(value.slot, "token");
    assert_eq!(
        value.value_enc,
        format!("sealed for {}", value.id).into_bytes()
    );
    // The vault's removal and the change of the master password see it.
    assert_eq!(values(&db).await, 1);
    assert_eq!(access(&db, OTHER).await, None);
}

/// The address and the values are read together: beside changes that move them back and forth a
/// value is never seen with the other address.
#[tokio::test]
async fn an_address_is_never_read_with_the_values_of_another() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db = Db::open(dir.path().join("rcommander.db"))
        .await
        .expect("open");
    let other = "https://vault.example.org/";
    let writer = db.clone();
    let changes = tokio::spawn(async move {
        for round in 0..60 {
            let address = if round % 2 == 0 { ADDRESS } else { other };
            writer
                .save_secret_source_access(PLUGIN, KEY, address, true)
                .await
                .expect("saved");
            writer
                .store_secret_source_access_secret(PLUGIN, address, "token", |_| {
                    Ok::<_, ()>(address.as_bytes().to_vec())
                })
                .await
                .expect("stored")
                .expect("sealed");
        }
    });
    while !changes.is_finished() {
        let read = db.sealed_secret_source_access(PLUGIN).await.expect("read");
        for value in read.iter().flat_map(|(_, values)| values) {
            let (access, _) = read.as_ref().expect("an access");
            assert_eq!(value.value_enc, access.address.as_bytes());
        }
        tokio::task::yield_now().await;
    }
    changes.await.expect("written");
}

/// Saved again as it was, the values stay; the approval can be taken back alone.
#[tokio::test]
async fn the_same_address_keeps_its_values() {
    let db = with_access().await;
    db.save_secret_source_access(PLUGIN, KEY, ADDRESS, false)
        .await
        .expect("saved");
    let kept = access(&db, PLUGIN).await.expect("an access");
    assert!(!kept.approved);
    assert_eq!(kept.slots, ["token"]);
}

/// The values and the approval were given for one server and one author: another address or
/// another key has neither until the person gives them anew.
#[tokio::test]
async fn another_address_or_key_drops_the_values_and_the_approval() {
    for (key, address) in [
        (KEY, "https://vault.example.org/"),
        (KEY, "https://vault.example.net:8443/"),
        ("YW5vdGhlci1rZXk=", ADDRESS),
    ] {
        let db = with_access().await;
        db.save_secret_source_access(PLUGIN, key, address, false)
            .await
            .expect("saved");
        let changed = access(&db, PLUGIN).await.expect("an access");
        assert_eq!(changed.address, address);
        assert!(!changed.approved, "{address}");
        assert!(changed.slots.is_empty(), "{address}");
        assert_eq!(values(&db).await, 0);

        let db = with_access().await;
        db.save_secret_source_access(PLUGIN, key, address, true)
            .await
            .expect("saved");
        let approved = access(&db, PLUGIN).await.expect("an access");
        assert!(approved.approved, "approved for the new address");
        assert_eq!(values(&db).await, 0, "the old values are gone all the same");
    }
}

/// A value typed for one address is never stored with another that was saved meanwhile.
#[tokio::test]
async fn a_value_is_stored_for_its_own_address_only() {
    let db = with_access().await;
    let refused = store(&db, "https://vault.example.org/", "token").await;
    assert!(matches!(refused, Err(SourceAccessError::NotFound)));
    let refused = store(&db, ADDRESS, "No Slot").await;
    assert!(matches!(refused, Err(SourceAccessError::Invalid)));
    let failed = db
        .store_secret_source_access_secret(PLUGIN, ADDRESS, "second", |_| Err::<Vec<u8>, _>("no"))
        .await
        .expect("written nothing");
    assert_eq!(failed, Err("no"));
    assert_eq!(access(&db, PLUGIN).await.expect("kept").slots, ["token"]);
}

#[tokio::test]
async fn removing_the_access_or_the_plugin_removes_the_values() {
    let db = with_access().await;
    assert!(db.delete_secret_source_access(PLUGIN).await.expect("gone"));
    assert!(!db.delete_secret_source_access(PLUGIN).await.expect("gone"));
    assert_eq!(values(&db).await, 0);

    let db = with_access().await;
    for id in [PLUGIN, OTHER] {
        sqlx::query("INSERT INTO plugins (id) VALUES (?)")
            .bind(id)
            .execute(&mut *db.writer().await)
            .await
            .expect("a plugin");
    }
    assert!(db.remove_plugin(OTHER).await.expect("removed"));
    assert!(access(&db, PLUGIN).await.is_some(), "another plugin's");
    assert!(db.remove_plugin(PLUGIN).await.expect("removed"));
    assert_eq!(access(&db, PLUGIN).await, None);
    assert_eq!(values(&db).await, 0);
}

#[tokio::test]
async fn bad_fields_are_refused() {
    let db = Db::open_in_memory().await.expect("open");
    let long = format!("https://{}/", "x".repeat(2048));
    for (plugin, key, address) in [
        ("../../etc", KEY, ADDRESS),
        (PLUGIN, "", ADDRESS),
        (PLUGIN, KEY, " "),
        (PLUGIN, KEY, "https://x/ y"),
        (PLUGIN, KEY, "https://x/\ny"),
        (PLUGIN, KEY, long.as_str()),
    ] {
        let refused = db
            .save_secret_source_access(plugin, key, address, true)
            .await;
        assert!(
            matches!(refused, Err(SourceAccessError::Invalid)),
            "{plugin} {address}"
        );
    }
}
