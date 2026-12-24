use std::collections::BTreeMap;

use super::{
    MAX_CONNECTION_FIELDS, PluginConnection, PluginConnectionDraft, PluginConnectionError,
    PluginConnectionId,
};
use crate::{Db, SECRET_COLUMNS, connections::FolderId};

const PLUGIN: &str = "019d0000-0000-7000-8000-0000000000c1";
const OTHER: &str = "019d0000-0000-7000-8000-0000000000c2";
const KEY: &str = "bWFkZS11cC1wdWJsaWMta2V5LW9uZS1vbmUtb25lLTE=";
const ADDRESS: &str = "https://storage.example.net/";

fn draft(name: &str) -> PluginConnectionDraft {
    PluginConnectionDraft {
        folder_id: None,
        name: name.to_owned(),
        plugin_id: PLUGIN.to_owned(),
        plugin_key: KEY.to_owned(),
        address: ADDRESS.to_owned(),
        fields: BTreeMap::from([("region".to_owned(), "eu-central-1".to_owned())]),
        approved: true,
        signed_slots: Some(vec!["secret_key".to_owned()]),
    }
}

async fn with_connection() -> (Db, PluginConnectionId) {
    let db = Db::open_in_memory().await.expect("open");
    let id = db
        .create_plugin_connection(&draft("Backups"))
        .await
        .expect("created");
    store(&db, id, ADDRESS, "secret_key").await.expect("stored");
    (db, id)
}

async fn store(
    db: &Db,
    id: PluginConnectionId,
    address: &str,
    slot: &str,
) -> Result<(), PluginConnectionError> {
    db.store_plugin_connection_secret(id, address, slot, |row| {
        Ok::<_, ()>(format!("sealed for {row}").into_bytes())
    })
    .await
    .map(|sealed| sealed.expect("sealed"))
}

async fn values(db: &Db) -> u64 {
    db.stored_secrets(SECRET_COLUMNS).await.expect("count")
}

#[tokio::test]
async fn a_connection_is_kept_with_the_slots_it_holds() {
    let (db, id) = with_connection().await;
    let kept = db.plugin_connection(id).await.expect("read");
    assert_eq!(
        kept,
        PluginConnection {
            id,
            folder_id: None,
            name: "Backups".to_owned(),
            plugin_id: PLUGIN.to_owned(),
            plugin_key: KEY.to_owned(),
            address: ADDRESS.to_owned(),
            fields: draft("").fields,
            approved: true,
            signed_slots: Some(vec!["secret_key".to_owned()]),
            slots: vec!["secret_key".to_owned()],
        }
    );
    assert_eq!(db.plugin_connections().await.expect("list"), [kept]);
    store(&db, id, ADDRESS, "access_key").await.expect("stored");
    let (with, sealed) = db.plugin_connection_sealed(id).await.expect("read");
    assert_eq!(
        (with.address.as_str(), with.plugin_key.as_str()),
        (ADDRESS, KEY)
    );
    let slots: Vec<&str> = sealed.iter().map(|value| value.slot.as_str()).collect();
    assert_eq!(slots, ["access_key", "secret_key"]);
    assert_eq!(with.slots, slots);
    for sealed in &sealed {
        let own = format!("sealed for {}", sealed.row);
        assert_eq!(sealed.value, own.into_bytes());
    }
    let gone = db.delete_plugin_connection_secret(id, "access_key").await;
    assert!(gone.expect("removed"));
    // The vault's removal and the change of the master password see it.
    assert_eq!(values(&db).await, 1);
    let gone = db.delete_plugin_connection_secret(id, "secret_key").await;
    assert!(gone.expect("removed"));
    assert_eq!(values(&db).await, 0);
}

/// The name and the form's fields are no reason to ask for the access again; the approval can be
/// taken back alone.
#[tokio::test]
async fn the_same_address_keeps_its_values() {
    let (db, id) = with_connection().await;
    let mut changed = draft("Archive");
    changed.fields.insert("bucket".into(), "photos".into());
    changed.approved = false;
    db.update_plugin_connection(id, &changed)
        .await
        .expect("saved");
    let kept = db.plugin_connection(id).await.expect("read");
    assert_eq!((kept.name.as_str(), kept.approved), ("Archive", false));
    assert_eq!(kept.fields, changed.fields);
    assert_eq!(kept.slots, ["secret_key"]);
}

/// The values and the approval were given for one server and one author: another address or another
/// key has neither until the person gives them anew.
#[tokio::test]
async fn another_address_or_key_drops_the_values_and_the_approval() {
    for (key, address) in [
        (KEY, "https://storage.example.org/"),
        (KEY, "https://storage.example.net:8443/"),
        ("YW5vdGhlci1rZXk=", ADDRESS),
    ] {
        for approved in [false, true] {
            let (db, id) = with_connection().await;
            let changed = PluginConnectionDraft {
                plugin_key: key.to_owned(),
                address: address.to_owned(),
                approved,
                ..draft("Backups")
            };
            db.update_plugin_connection(id, &changed)
                .await
                .expect("saved");
            let kept = db.plugin_connection(id).await.expect("read");
            assert_eq!(kept.approved, approved, "{address}");
            assert!(kept.slots.is_empty(), "{address}");
            assert_eq!(values(&db).await, 0, "the old values are gone either way");
        }
    }
}

/// A value typed for one address is never stored with another that was saved meanwhile.
#[tokio::test]
async fn a_value_is_stored_for_its_own_address_only() {
    let (db, id) = with_connection().await;
    let refused = store(&db, id, "https://storage.example.org/", "secret_key").await;
    assert!(matches!(
        refused,
        Err(PluginConnectionError::AddressInvalid)
    ));
    let refused = store(&db, id, ADDRESS, "No Slot").await;
    assert!(matches!(refused, Err(PluginConnectionError::SlotInvalid)));
    let refused = store(&db, PluginConnectionId(99), ADDRESS, "token").await;
    assert!(matches!(
        refused,
        Err(PluginConnectionError::NotFound { .. })
    ));
    let failed = db
        .store_plugin_connection_secret(id, ADDRESS, "second", |_| Err::<Vec<u8>, _>("no"))
        .await
        .expect("written nothing");
    assert_eq!(failed, Err("no"));
    let kept = db.plugin_connection(id).await.expect("read");
    assert_eq!(kept.slots, ["secret_key"]);
}

#[tokio::test]
async fn a_connection_stays_its_plugins() {
    let (db, id) = with_connection().await;
    let moved = PluginConnectionDraft {
        plugin_id: OTHER.to_owned(),
        ..draft("Backups")
    };
    let refused = db.update_plugin_connection(id, &moved).await;
    assert!(matches!(refused, Err(PluginConnectionError::PluginInvalid)));
    assert_eq!(values(&db).await, 1);
}

/// A plugin installed again finds its connections, but none it may reach before the person says so.
#[tokio::test]
async fn a_removed_plugin_leaves_the_form_without_access() {
    let (db, id) = with_connection().await;
    for plugin in [PLUGIN, OTHER] {
        sqlx::query("INSERT INTO plugins (id) VALUES (?)")
            .bind(plugin)
            .execute(&mut *db.writer().await)
            .await
            .expect("a plugin");
    }
    assert!(db.remove_plugin(OTHER).await.expect("removed"));
    assert_eq!(values(&db).await, 1, "another plugin's");
    assert!(db.remove_plugin(PLUGIN).await.expect("removed"));
    let left = db.plugin_connection(id).await.expect("still there");
    assert!(!left.approved && left.slots.is_empty());
    assert_eq!(left.address, ADDRESS);
    assert_eq!(values(&db).await, 0);
}

#[tokio::test]
async fn a_deleted_connection_takes_its_values_and_its_id_along() {
    let (db, id) = with_connection().await;
    db.delete_plugin_connection(id).await.expect("deleted");
    assert_eq!(values(&db).await, 0);
    let again = db.delete_plugin_connection(id).await;
    assert!(matches!(again, Err(PluginConnectionError::NotFound { .. })));
    let next = db
        .create_plugin_connection(&draft("Backups"))
        .await
        .expect("created");
    assert_ne!(next, id, "a tab of the old one never opens the new one");
}

#[tokio::test]
async fn bad_values_are_refused() {
    let (db, _) = with_connection().await;
    type Change = fn(&mut PluginConnectionDraft);
    let cases: [(&str, Change); 12] = [
        ("name_taken", |draft| draft.name = "BACKUPS".into()),
        ("name_invalid", |draft| draft.name = " ".into()),
        ("name_invalid", |draft| draft.name = "a\nb".into()),
        ("folder_not_found", |draft| {
            draft.folder_id = Some(FolderId(77));
        }),
        ("plugin_connection_plugin_invalid", |draft| {
            draft.plugin_id = "../../etc".into();
        }),
        ("plugin_connection_plugin_invalid", |draft| {
            draft.plugin_key.clear();
        }),
        ("plugin_connection_address_invalid", |draft| {
            draft.address = "https://x/ y".into();
        }),
        ("plugin_connection_address_invalid", |draft| {
            draft.address = format!("https://{}/", "x".repeat(2048));
        }),
        ("plugin_connection_field_invalid", |draft| {
            draft.fields.insert("No Key".into(), String::new());
        }),
        ("plugin_connection_field_invalid", |draft| {
            draft.fields.insert("region".into(), "a\r\nb".into());
        }),
        ("plugin_connection_field_invalid", |draft| {
            draft.fields.insert("region".into(), "x".repeat(1025));
        }),
        ("plugin_connection_field_invalid", |draft| {
            for index in 0..MAX_CONNECTION_FIELDS {
                draft.fields.insert(format!("field_{index}"), String::new());
            }
        }),
    ];
    for (code, change) in cases {
        let mut bad = draft("New");
        change(&mut bad);
        let refused = db.create_plugin_connection(&bad).await.expect_err(code);
        assert_eq!(refused.code(), code);
        assert!(PluginConnectionError::ALL_CODES.contains(&code));
    }
    assert_eq!(db.plugin_connections().await.expect("list").len(), 1);
}

/// A folder with one inside is not empty, and one deleted with its contents counts it.
#[tokio::test]
async fn a_folder_is_not_empty_with_one_inside() {
    let db = Db::open_in_memory().await.expect("db");
    let folder = db.create_folder(None, "Storage").await.expect("folder");
    let mut inside = draft("Backups");
    inside.folder_id = Some(folder.id);
    let id = db.create_plugin_connection(&inside).await.expect("created");
    let refused = db.delete_folder(folder.id, false).await;
    assert_eq!(refused.expect_err("not empty").code(), "folder_not_empty");
    let removed = db.delete_folder(folder.id, true).await.expect("deleted");
    assert_eq!((removed.folders, removed.connections), (1, 1));
    let gone = db.plugin_connection(id).await.expect_err("gone too");
    assert_eq!(gone.code(), "plugin_connection_not_found");
}

/// Another name and folder leave everything else as it is by now: an approval taken back stays so,
/// and an address and its values entered meanwhile stay too.
#[tokio::test]
async fn another_name_or_folder_leaves_the_access_as_it_is() {
    let (db, id) = with_connection().await;
    let folder = db
        .create_folder(None, "Storage")
        .await
        .expect("a folder")
        .id;
    let mut now = draft("Backups");
    now.address = "https://storage.example.org/".to_owned();
    now.approved = false;
    db.update_plugin_connection(id, &now).await.expect("saved");
    store(&db, id, &now.address, "secret_key")
        .await
        .expect("stored");
    let before = db.plugin_connection(id).await.expect("read");

    db.place_plugin_connection(id, " Archive ", Some(folder))
        .await
        .expect("placed");
    let after = db.plugin_connection(id).await.expect("read");
    assert_eq!(
        after,
        PluginConnection {
            name: "Archive".to_owned(),
            folder_id: Some(folder),
            ..before
        }
    );
    let refused = db.place_plugin_connection(id, " ", None).await;
    assert!(matches!(refused, Err(PluginConnectionError::NameInvalid)));
    let refused = db
        .place_plugin_connection(id, "A", Some(FolderId(99)))
        .await;
    assert!(matches!(
        refused,
        Err(PluginConnectionError::FolderNotFound)
    ));
    let gone = db
        .place_plugin_connection(PluginConnectionId(99), "A", None)
        .await;
    assert!(matches!(gone, Err(PluginConnectionError::NotFound { .. })));
}

/// The slots go with the approval; one given before they were stored is completed once, and no
/// other is touched.
#[tokio::test]
async fn an_approval_keeps_the_slots_it_was_given_for() {
    let (db, id) = with_connection().await;
    let signed = async || {
        let kept = db.plugin_connection(id).await.expect("read");
        kept.signed_slots
    };
    let own = ["secret_key".to_owned()];
    let other = ["access_key".to_owned()];
    let adopted = db.adopt_signed_slots(PLUGIN, KEY, &other).await;
    assert_eq!(adopted.expect("read"), 0, "it has its own");
    assert_eq!(signed().await.as_deref(), Some(&own[..]));

    let mut old = draft("Backups");
    old.signed_slots = None;
    db.update_plugin_connection(id, &old)
        .await
        .expect("as before the migration");
    for (plugin, key) in [(OTHER, KEY), (PLUGIN, "another")] {
        let adopted = db.adopt_signed_slots(plugin, key, &other).await;
        assert_eq!(adopted.expect("read"), 0);
    }
    assert_eq!(signed().await, None);
    let adopted = db.adopt_signed_slots(PLUGIN, KEY, &other).await;
    assert_eq!(adopted.expect("written"), 1);
    assert_eq!(signed().await.as_deref(), Some(&other[..]));

    let mut taken_back = draft("Backups");
    taken_back.approved = false;
    db.update_plugin_connection(id, &taken_back)
        .await
        .expect("saved");
    assert_eq!(signed().await, None);
    let adopted = db.adopt_signed_slots(PLUGIN, KEY, &other).await;
    assert_eq!(adopted.expect("read"), 0, "nothing is approved");
}
