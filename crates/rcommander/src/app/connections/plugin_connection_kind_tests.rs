//! The choice of a new connection's kind under the keyboard (RC-130-38).

use iced::keyboard::key::Named;
use rc_engine::ConnectionPluginInfo;

use super::{super::KIND_STOP, PLUGIN, PluginConnMsg, manager, plugin};
use crate::{
    app::{
        Effect, Message,
        connections::{self, ConnMsg},
        field_walk::probe::Screen,
    },
    theme,
};

/// RC-130-38: the arrows go through every kind of a new connection; each brings another form, and
/// the keyboard stays on the choice instead of the name.
#[tokio::test]
async fn the_arrows_go_through_the_kinds_of_a_new_connection() {
    let mut manager = manager(Vec::new());
    let other = ConnectionPluginInfo {
        id: "another-plugin".into(),
        name: "Another".into(),
        ..plugin()
    };
    manager.plugin_kinds.plugins.push(other);
    manager.on_plugin_connection(PluginConnMsg::Kind(None));
    let steps = [
        (Named::ArrowDown, Some(PLUGIN)),
        (Named::ArrowDown, Some("another-plugin")),
        (Named::ArrowUp, Some(PLUGIN)),
        (Named::ArrowUp, None),
    ];
    let mut stop = KIND_STOP;
    for (key, expected) in steps {
        let sent = {
            let mut screen = Screen::new(connections::body(&manager, theme::tokens(false))).await;
            screen.focus(stop);
            screen.press(key).0
        };
        let [Message::Connections(ConnMsg::Plugin(PluginConnMsg::Kind(kind)))] = &sent[..] else {
            panic!("the choice has the keyboard, sent {sent:?}");
        };
        assert_eq!(kind.as_deref(), expected);
        let effects = manager.on_plugin_connection(PluginConnMsg::Kind(kind.clone()));
        let [Effect::FocusHere(id)] = effects[..] else {
            panic!("the keyboard goes somewhere");
        };
        stop = id;
    }
}
