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
