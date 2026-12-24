use super::*;

/// A note of `workspaces.apply` names what was left out with its code's message; a note without
/// a code stays as it is.
#[test]
fn a_skipped_note_is_put_in_words() {
    assert_eq!(
        skipped_note("workspace_connection:build server"),
        format!("{} (build server)", error_text("workspace_connection"))
    );
    assert_eq!(skipped_note("left as it is"), "left as it is");
    assert_eq!(skipped_note("C:\\x"), "C:\\x", "a drive letter is no code");
}

/// RC-120-79: the start workspace changed in the settings is read again, for the form's switch.
#[tokio::test]
async fn a_start_workspace_set_elsewhere_is_read_again() {
    use crate::app::{Effect, Message, harness::Harness};

    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = Harness::headless(root.path()).await;
    let changed = Message::Engine(rc_engine::EngineEvent::SettingChanged {
        key: rc_engine::workspaces::ON_START_KEY.into(),
    });
    assert!(matches!(harness.app.apply(changed)[..], [Effect::Task(_)]));
}

/// RC-130-73: both ways to save the panels name the tabs left out; when none is, a new workspace
/// has no note and Take current state its text of before.
#[tokio::test]
async fn saving_the_panels_names_the_tabs_left_out() {
    use rc_engine::WorkspacesOutcome;

    use crate::app::{Message, harness::Harness};

    let (_root, mut harness) = Harness::temp().await;
    let missing = LeftOut {
        unsupported: 1,
        over_limit: 2,
    };
    let told = Counted::now().workspace_left_out(missing);
    assert!(told.is_some());
    for (then, whole) in [
        (Then::Created, None),
        (Then::Captured, Some(t!("workspaces.captured").to_owned())),
    ] {
        for (left_out, wanted) in [(missing, told.clone()), (LeftOut::default(), whole)] {
            harness.app.workspaces = Some(WorkspaceWindow::default());
            let saved = WorkspacesOutcome::Saved { id: 7, left_out };
            let answer = Box::new(Ok(Outcome::Workspaces(Box::new(saved))));
            harness
                .send(Message::Workspaces(WsMsg::Answer(then, answer)))
                .await;
            let window = harness.app.workspaces.as_ref().expect("open");
            assert_eq!(
                window.note,
                wanted.map(|note| (note, false)),
                "{then:?} {left_out:?}"
            );
        }
    }
}
