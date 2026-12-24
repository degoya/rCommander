//! The connections of connection plugins (RC-130-09): listing them, and setting one up.

use super::{CommandClass, CommandSpec};

/// This group's rows, sorted by id.
pub(super) const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "plugin_connections.delete",
        class: CommandClass::GuiOnly,
        summary: "Remove a plugin's connection with its stored secrets; its open tabs go home",
    },
    CommandSpec {
        id: "plugin_connections.list",
        class: CommandClass::Read,
        summary: "The connections of connection plugins: name, plugin, location and whether each can be opened; never what was entered",
    },
    CommandSpec {
        id: "plugin_connections.place",
        class: CommandClass::GuiOnly,
        summary: "Give a plugin's connection another name or folder; its address, approval and secrets stay as they are",
    },
    CommandSpec {
        id: "plugin_connections.save",
        class: CommandClass::GuiOnly,
        summary: "Set up or change a plugin's connection: name, folder, address, fields and the secrets it uses",
    },
];

/// This group's [`super::Command`] variants, each after its id: `command.rs` gathers the
/// groups' lists into the enum, its serde names and [`super::Command::id`].
macro_rules! commands {
    ($next:ident, $rest:tt, { $($done:tt)* }) => {
        $next! { $rest, { $($done)*
            "plugin_connections.delete" => DeletePluginConnection {
                connection: PluginConnectionId,
            },
            "plugin_connections.list" => ListPluginConnections {},
            "plugin_connections.place" => PlacePluginConnection(PluginConnectionPlace),
            "plugin_connections.save" => SavePluginConnection(PluginConnectionRequest),
        } }
    };
}
pub(super) use commands;
