use super::*;
use crate::connections::{ConnectionDraft, ConnectionPatch, EndpointRule};

async fn with_connection() -> (Db, ConnectionId) {
    let db = Db::open_in_memory().await.expect("open");
    let draft = ConnectionDraft::new("web", "example.org");
    let id = db.create_connection(None, &draft).await.expect("create").id;
    (db, id)
}

#[tokio::test]
async fn the_choice_is_off_until_set_and_goes_with_the_connection() {
    let (db, id) = with_connection().await;
    assert_eq!(db.root_files(id).await.expect("read"), RootFiles::default());
    let on = RootFiles {
        enabled: true,
        server_path: Some("/opt/sftp-server".to_owned()),
    };
    db.set_root_files(id, &on).await.expect("set");
    assert_eq!(db.root_files(id).await.expect("read"), on);
    db.set_root_files(id, &RootFiles::default())
        .await
        .expect("off");
    assert_eq!(db.root_files(id).await.expect("read"), RootFiles::default());

    db.set_root_files(id, &on).await.expect("set");
    db.delete_connection(id).await.expect("deleted");
    assert_eq!(db.root_files(id).await.expect("read"), RootFiles::default());
    let gone = db.set_root_files(id, &on).await;
    assert!(matches!(
        gone,
        Err(ConnectionError::ConnectionNotFound { .. })
    ));
}

/// A person allowed root on this server: an MCP call cannot point the connection at another.
#[tokio::test]
async fn the_endpoint_stays_while_the_files_are_roots() {
    let (db, id) = with_connection().await;
    let elsewhere = ConnectionPatch {
        host: Some("other.example.org".to_owned()),
        ..ConnectionPatch::default()
    };
    let rule = EndpointRule::KeepWhileSecretsHeld;
    let on = RootFiles {
        enabled: true,
        server_path: None,
    };
    db.set_root_files(id, &on).await.expect("set");
    let moved = db.update_connection_with(id, &elsewhere, rule).await;
    assert!(matches!(
        moved,
        Err(ConnectionError::EndpointChangeNeedsGui { .. })
    ));
    db.set_root_files(id, &RootFiles::default())
        .await
        .expect("off");
    db.update_connection_with(id, &elsewhere, rule)
        .await
        .expect("free to move");
}
