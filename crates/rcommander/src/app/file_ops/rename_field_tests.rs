//! The field of Shift+F6 in the drawn window: the keyboard reaches it in its row of the list.

use rc_engine::PanelId;

use super::RENAME_ID;
use crate::app::{
    Message,
    harness::{Harness, Window},
};

/// The field takes what is typed, in the list, in the brief view and on a tile; also when the
/// cursor came to its row in the same step.
#[tokio::test]
async fn what_is_typed_reaches_the_rename_field_in_every_view() {
    for view in ["", "Ctrl+F1", "Ctrl+Shift+F1"] {
        let root = tempfile::tempdir().expect("temp dir");
        for name in ["a.txt", "b.txt"] {
            std::fs::write(root.path().join(name), b"x").expect("write");
        }
        let mut harness = Harness::headless(root.path()).await;
        if !view.is_empty() {
            harness.press(view).await;
        }
        let mut window = Window::new().await;
        // Drawn once with the cursor elsewhere.
        window.nodes(&mut harness).await;
        harness.send(Message::Click(PanelId::Left, 2)).await;
        harness.press("Shift+F6").await;
        window.focus(&harness, RENAME_ID);
        window.write(&mut harness, "7").await;
        let rename = harness.app.file_ops.rename.as_ref().expect("the editor");
        assert!(rename.text.contains('7'), "{view:?}: {}", rename.text);
    }
}
