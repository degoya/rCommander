//! A panel whose tab came back not connected (RC-130-14). That selecting it connects is the
//! engine's (`tabs/shown_tests.rs`); here is what the window asks for, and when.

use rc_db::{Db, StoredTab};
use rc_engine::{AuthMethod, Command, ConnectionDraft, ConnectionKind, Outcome, PanelId};
use rc_vfs::{BackendId, VfsPath};

use crate::app::{
    Effect, Message,
    harness::{Harness, chord, headless_engine},
};

const LEFT: PanelId = PanelId::Left;

/// A harness whose left panel came back with a tab on an FTP connection.
async fn restored(root: &std::path::Path) -> Harness {
    let db = Db::open_in_memory().await.expect("db");
    let engine = headless_engine(root).await;
    assert!(engine.attach_db(db.clone()));
    let create = Command::CreateConnection {
        folder_id: None,
        connection: ConnectionDraft {
            kind: ConnectionKind::Ftp,
            username: Some("web".to_owned()),
            auth_method: AuthMethod::Password,
            ..ConnectionDraft::new("web", "127.0.0.1")
        },
    };
    let Ok(Outcome::Connection { connection }) = engine.dispatch(create).await else {
        panic!("a connection");
    };
    let path = VfsPath {
        backend: BackendId::Ftp {
            connection_id: connection.id.0,
        },
        path: "/srv/www".into(),
    };
    db.save_tabs(&[StoredTab {
        panel: "left".to_owned(),
        position: 0,
        active: true,
        locked: false,
        location: serde_json::to_string(&path).expect("encodes"),
        sort: String::new(),
        mode: String::new(),
        title: None,
        file_filter: "null".to_owned(),
        history: Vec::new(),
    }])
    .await
    .expect("stored");
    engine.restore_tabs().await.expect("restored");
    Harness::new(engine)
}

/// The commands `message` sends to the engine.
fn asked(harness: &mut Harness, message: Message) -> Vec<Command> {
    let mut commands = Vec::new();
    for effect in harness.app.apply(message) {
        if let Effect::Dispatch(_, sent) = effect {
            commands.extend(sent);
        }
    }
    commands
}

fn selects(command: &Command) -> bool {
    matches!(command, Command::SelectTab(request) if request.panel == Some(LEFT))
}

#[tokio::test]
async fn enter_opens_the_tab_and_moving_around_does_not() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = restored(root.path()).await;
    let pane = harness.app.pane(LEFT);
    assert!(pane.state.unconnected);
    assert_eq!(pane.rows(), 0, "no row `..` either");

    for keys in ["ArrowDown", "End"] {
        let sent = asked(&mut harness, Message::Key(chord(keys)));
        assert!(!sent.iter().any(selects), "{keys}: {sent:?}");
    }
    let sent = asked(&mut harness, Message::Key(chord("Enter")));
    assert!(matches!(&sent[..], [only] if selects(only)), "{sent:?}");
}

#[tokio::test]
async fn a_click_makes_the_panel_the_active_one_and_opens_its_tab() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = restored(root.path()).await;
    harness.app.active = PanelId::Right;
    let sent = asked(&mut harness, Message::Open(LEFT, 0));
    assert!(
        matches!(
            &sent[..],
            [Command::SwitchActivePanel { panel: Some(LEFT) }, open] if selects(open)
        ),
        "{sent:?}"
    );
    // A panel with a list is clicked as ever.
    let sent = asked(&mut harness, Message::Open(PanelId::Right, 0));
    assert!(
        !sent
            .iter()
            .any(|command| matches!(command, Command::SelectTab(_))),
        "{sent:?}"
    );
}
