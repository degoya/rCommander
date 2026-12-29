use rc_engine::{CommandRef, Outcome, StartItem, StartItemKind, UserCommand};

use super::*;
use crate::app::{
    Message,
    harness::Harness,
    unsaved::{
        Answer,
        cases::{self, Case, answered, asks, opened},
    },
    user_commands::{OwnMsg, calls::Then, form::StartMsg},
};

fn command(id: i64, name: &str) -> UserCommand {
    UserCommand {
        id,
        name: name.into(),
        action: CommandRef::default(),
        tooltip: String::new(),
        icon_path: String::new(),
        icon_index: 0,
    }
}

fn say(message: UcMsg) -> Message {
    Message::UserCommands(message)
}

fn title(text: &str) -> Message {
    say(UcMsg::Start(StartMsg::Title(text.into())))
}

impl Case for CommandsWindow {
    const STORED: &'static str = "em_a";
    const TYPED: &'static str = "em_typed";

    fn open(harness: &mut Harness) {
        let commands = vec![command(1, "em_a"), command(2, "em_b")];
        let items = vec![StartItem {
            id: 4,
            parent: None,
            depth: 0,
            kind: StartItemKind::Item,
            title: "Entry".into(),
            action: Some(CommandRef::default()),
        }];
        known::set_commands(commands.clone());
        known::set_start_menu(items.clone());
        let mut window = CommandsWindow::default();
        window.refresh_commands(&commands);
        window.refresh_start(&items);
        harness.app.user_commands.window = Some(window);
    }

    fn typed(text: &str) -> Message {
        say(UcMsg::Own(OwnMsg::Name(text.into())))
    }

    fn text(&self) -> String {
        self.own.as_ref().expect("a form").name.clone()
    }

    fn close() -> Message {
        say(UcMsg::Close)
    }

    fn number(&self) -> Option<u64> {
        match self.tab {
            Tab::Own => self.own.as_ref()?.stored.number(),
            Tab::Start => self.start.as_ref()?.stored.number(),
        }
    }

    fn saved(number: u64, stored: bool) -> Message {
        let answer = if stored {
            Ok(Outcome::WslDistros {
                distros: Vec::new(),
            })
        } else {
            Err("user_command_name")
        };
        say(UcMsg::Answer(Then::OwnSaved(number), Box::new(answer)))
    }

    fn failed(&self) -> bool {
        self.note.as_ref().is_some_and(|(_, error)| *error)
    }
}

fn window(harness: &Harness) -> &CommandsWindow {
    CommandsWindow::of(&harness.app).expect("open")
}

#[tokio::test]
async fn changes_are_asked_about_before_they_go() {
    cases::whole_flow::<CommandsWindow>().await;
}

/// Another row, by a click or a key, and a new command wait for the answer; the row itself keeps
/// the changes.
#[tokio::test]
async fn another_row_asks_first() {
    let (_root, mut harness) = opened::<CommandsWindow>(false).await;
    harness.send(say(UcMsg::Select(2))).await;
    assert_eq!(window(&harness).cursor, Some(2), "nothing to ask about");
    harness.send(say(UcMsg::Select(1))).await;

    harness.send(CommandsWindow::typed("em_typed")).await;
    harness.send(say(UcMsg::Select(1))).await;
    assert_eq!(window(&harness).text(), "em_typed", "its own row");
    for step in [UcMsg::Select(2), UcMsg::Step(1), UcMsg::New] {
        harness.send(say(step.clone())).await;
        assert!(asks::<CommandsWindow>(&harness), "{step:?}");
        harness.press("Escape").await;
        assert_eq!(window(&harness).cursor, Some(1), "{step:?}");
        assert_eq!(window(&harness).text(), "em_typed", "{step:?}");
    }

    harness.send(say(UcMsg::Step(1))).await;
    harness.press("Enter").await;
    assert_eq!(window(&harness).cursor, Some(1), "the save first");
    answered::<CommandsWindow>(&mut harness, true).await;
    assert_eq!(window(&harness).cursor, Some(2));
    assert_eq!(window(&harness).text(), "em_b");

    harness.send(CommandsWindow::typed("em_typed")).await;
    harness.send(say(UcMsg::New)).await;
    harness.send(say(UcMsg::Unsaved(Answer::Discard))).await;
    assert_eq!(window(&harness).form_id(), None, "the new one");
    assert_eq!(window(&harness).text(), "em_");
}

/// The filter narrows the list alone: a form with changes stays, its row hidden or not.
#[tokio::test]
async fn the_filter_leaves_a_changed_form_alone() {
    let (_root, mut harness) = opened::<CommandsWindow>(false).await;
    harness.send(CommandsWindow::typed("em_typed")).await;
    for filter in ["em_b", "nothing", ""] {
        harness.send(say(UcMsg::Filter(filter.into()))).await;
        assert!(!asks::<CommandsWindow>(&harness), "{filter}");
        assert_eq!(window(&harness).text(), "em_typed", "{filter}");
        assert_eq!(window(&harness).cursor, Some(1), "{filter}");
    }
    harness.send(say(UcMsg::Filter("nothing".into()))).await;
    harness.send(say(UcMsg::Step(1))).await;
    assert_eq!(window(&harness).text(), "em_typed", "no row to go to");
    let list = known::commands();
    let window = CommandsWindow::of_mut(&mut harness.app).expect("open");
    window.refresh_commands(&list);
    assert_eq!(window.text(), "em_typed", "nor does a list read again");
}

/// Turning the tabs loses nothing and asks nothing; closing asks for one tab after the other.
#[tokio::test]
async fn both_tabs_are_asked_about() {
    let (_root, mut harness) = opened::<CommandsWindow>(false).await;
    harness.send(CommandsWindow::typed("em_typed")).await;
    harness.send(say(UcMsg::Tab(Tab::Start))).await;
    assert!(!asks::<CommandsWindow>(&harness));
    harness.send(title("Typed")).await;
    harness.send(say(UcMsg::Close)).await;
    assert_eq!(window(&harness).tab, Tab::Start);
    harness.send(say(UcMsg::Unsaved(Answer::Discard))).await;
    assert!(asks::<CommandsWindow>(&harness), "the other tab");
    assert_eq!(window(&harness).tab, Tab::Own);
    harness.press("Enter").await;
    answered::<CommandsWindow>(&mut harness, true).await;
    assert!(CommandsWindow::of(&harness.app).is_none());
}

/// A new command not touched closes at once, and can be saved as it is.
#[tokio::test]
async fn an_untouched_new_command_is_no_change() {
    let (_root, mut harness) = opened::<CommandsWindow>(false).await;
    harness.send(say(UcMsg::New)).await;
    assert!(window(&harness).savable() && !window(&harness).changed());
    harness.send(say(UcMsg::Close)).await;
    assert!(CommandsWindow::of(&harness.app).is_none());
}

/// The question before a deletion takes no double click for its yes (RC-130-100).
#[tokio::test]
async fn the_delete_question_waits_for_a_click() {
    let (_root, mut harness) = opened::<CommandsWindow>(false).await;
    harness.send(say(UcMsg::Delete)).await;
    let layer = harness.app.user_commands_layer(crate::theme::tokens(false));
    let layer = layer.expect("the window");
    let sent = crate::app::field_walk::settle_probe::waits(layer, "Delete").await;
    assert!(matches!(
        sent[..],
        [Message::UserCommands(UcMsg::Confirm(true))]
    ));
}
