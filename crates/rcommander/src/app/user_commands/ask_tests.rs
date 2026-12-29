use rc_engine::{AskRequest, AskSource, Command, PanelId};

use super::*;
use crate::app::harness::{Harness, tree};

fn request(source: AskSource) -> AskRequest {
    AskRequest {
        source,
        panel: PanelId::Right,
        params: "\"%P%N\"".into(),
        title: "Notepad".into(),
    }
}

#[test]
fn an_own_command_runs_again_with_the_parameters_typed() {
    let asked = request(AskSource::Own {
        name: "em_np".into(),
    });
    assert_eq!(
        command_of(&asked, "readme.txt".into()),
        Command::RunUserCommand {
            name: "em_np".into(),
            panel: Some(PanelId::Right),
            params: Some("readme.txt".into()),
        }
    );
}

#[test]
fn a_start_menu_entry_runs_again_with_the_parameters_typed() {
    let asked = request(AskSource::Start { id: 7 });
    assert_eq!(
        command_of(&asked, String::new()),
        Command::RunStartItem {
            id: 7,
            panel: Some(PanelId::Right),
            params: Some(String::new()),
        }
    );
}

/// RC-100-91: a file's internal association runs again with the parameters typed.
#[test]
fn an_association_runs_again_with_the_parameters_typed() {
    let asked = request(AskSource::Association {
        path: "/home/me/app.log".into(),
        verb: "open".into(),
    });
    assert_eq!(
        command_of(&asked, "-v %1".into()),
        Command::RunAssociation {
            panel: Some(PanelId::Right),
            path: Some("/home/me/app.log".into()),
            verb: "open".into(),
            params: Some("-v %1".into()),
        }
    );
}

/// The placeholders are filled in from the panels when the program runs: once one shows another
/// folder, nothing runs.
#[tokio::test]
async fn nothing_runs_once_a_panel_shows_another_folder() {
    let root = tree(&[("sub/", "")]);
    let mut harness = Harness::headless(root.path()).await;
    let asked = request(AskSource::Start { id: 7 });
    let _ = harness.app.ask_params(asked);
    let layer = harness.app.ask_layer(crate::theme::tokens(false));
    crate::app::field_walk::settle_probe::waits(layer.expect("the question"), "Run").await;
    let navigate = Command::Navigate {
        panel: Some(PanelId::Left),
        path: "sub".into(),
    };
    let engine = harness.app.engine().clone();
    engine.dispatch(navigate).await.expect("navigated");
    harness.settle().await;
    assert!(harness.app.on_ask(AskMsg::Run).is_empty());
    let ask = harness.app.user_commands.ask.as_ref().expect("still open");
    assert_eq!(ask.error, Some("folder_changed"));
    assert!(harness.app.on_ask(AskMsg::Cancel).is_empty());
    assert!(harness.app.user_commands.ask.is_none());
}
