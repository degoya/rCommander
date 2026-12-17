//! What an MCP call reaches of a server's files as root, without the gate of `rc-mcp`, whose
//! `root_ask_tests.rs` asks a person; and that no job of the engine passes the check by.

use std::time::Duration;

use rc_remote::testkit::SudoRule;

use super::super::root::tests::rooted;
use super::{McpRootWants, with_mcp_root_watch};
use crate::{Command, CommandClass, McpAnswer, McpAsk, McpVerdict, PanelId};

fn ask() -> McpAsk {
    McpAsk {
        tool: "list_dir".to_owned(),
        class: CommandClass::Read,
        arguments: Vec::new(),
        panel: None,
        cursor: false,
        session: None,
    }
}

#[tokio::test]
async fn an_unwatched_call_is_refused_and_so_is_an_answer_that_names_root() {
    let rooted = rooted(SudoRule::Free).await;
    rooted.option(true).await;
    rooted.drive().await.expect("root's files");
    let list = || Command::ListDir {
        panel: None,
        path: None,
    };
    let engine = rooted.engine();
    let refused = engine.dispatch_mcp(list()).await.expect_err("refused");
    assert_eq!(refused.code(), "root_files_ask");
    // The panel's state opens nothing: its answer is what names the files.
    let state = || Command::GetPanelState { panel: None };
    let refused = engine.dispatch_mcp(state()).await.expect_err("held back");
    assert_eq!(refused.code(), "root_files_ask");
    let (answer, wants) = with_mcp_root_watch(engine.dispatch_mcp(state())).await;
    answer.expect("the gate holds it back");
    let named = McpRootWants {
        refused: None,
        named: vec![rooted.h.id],
    };
    assert_eq!(wants, named);
    engine.dispatch(list()).await.expect("a person may");
}

#[tokio::test]
async fn calls_that_wait_for_one_question_share_its_answer() {
    let rooted = rooted(SudoRule::Free).await;
    let (engine, id) = (rooted.engine(), rooted.h.id);
    engine.attach_window();
    for (answer, verdict) in [
        (McpAnswer::Deny, McpVerdict::Denied),
        (McpAnswer::Allow, McpVerdict::Allowed),
    ] {
        let within = Duration::from_secs(30);
        let person = async {
            while engine.mcp_questions().is_empty() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            let open = engine.mcp_questions();
            assert_eq!(open.len(), 1, "one question");
            let question = open[0].id;
            engine
                .dispatch(Command::AnswerMcpQuestion { question, answer })
                .await
                .expect("answered");
        };
        let (first, second, ()) = tokio::join!(
            engine.ask_root_read(id, ask(), within),
            engine.ask_root_read(id, ask(), within),
            person
        );
        assert_eq!((first, second), (verdict, verdict));
        assert!(engine.mcp_questions().is_empty());
    }
    assert!(engine.root_read_allowed(id));
    // The tab turned back to the login's files ends it.
    rooted.option(true).await;
    rooted.drive().await.expect("root's files");
    let back = Command::PanelRootFiles {
        panel: Some(PanelId::Left),
        root: Some(false),
        folder: None,
        remember: false,
    };
    engine.dispatch(back).await.expect("the login's");
    assert!(!engine.root_read_allowed(id));
}

#[test]
fn every_job_of_the_engine_passes_the_check() {
    let mut open = vec![std::path::PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src"
    ))];
    while let Some(at) = open.pop() {
        for entry in std::fs::read_dir(&at).expect("a folder") {
            let path = entry.expect("an entry").path();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if path.is_dir() {
                open.push(path);
            } else if name.ends_with(".rs")
                && !name.ends_with("_tests.rs")
                && name != "root_agents.rs"
            {
                let text = std::fs::read_to_string(&path).expect("a source");
                let plain: String = text.split_whitespace().collect();
                assert!(!plain.contains("inner.ops.submit"), "{}", path.display());
            }
        }
    }
}
