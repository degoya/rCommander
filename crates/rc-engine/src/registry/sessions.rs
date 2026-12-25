//! The SSH sessions of the connections (RC-060-01).

use super::{CommandClass, CommandSpec};

/// This group's rows, sorted by id.
pub(super) const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "connections.connect",
        class: CommandClass::Write,
        summary: "Open the SSH session of a connection: host key checked, login by agent, key or password from the vault",
    },
    CommandSpec {
        id: "connections.disconnect",
        class: CommandClass::Write,
        summary: "Close the SSH or FTP session of a connection, or cancel its setup; panels showing the server go back to a local folder",
    },
    CommandSpec {
        id: "connections.key_setup",
        class: CommandClass::GuiOnly,
        summary: "Look at an SSH connection's server and ask whether its key sign-in is set up; changes nothing",
    },
    CommandSpec {
        id: "connections.key_setup_answer",
        class: CommandClass::GuiOnly,
        summary: "Answer that question: yes stores the key, enters its public half on the server and signs in with it",
    },
    CommandSpec {
        id: "connections.root_files",
        class: CommandClass::Read,
        summary: "Whether an SSH connection shows its server's files as root, and where its sftp-server is",
    },
    CommandSpec {
        id: "connections.session_prefs",
        class: CommandClass::Read,
        summary: "A connection's SSH session settings: auth order, agent key, keepalive, idle close",
    },
    CommandSpec {
        id: "connections.set_root_files",
        class: CommandClass::GuiOnly,
        summary: "Show an SSH connection's files as root over sudo, or as its login again",
    },
    CommandSpec {
        id: "connections.set_session_prefs",
        class: CommandClass::Write,
        summary: "Change a connection's SSH session settings, used by its next session",
    },
    CommandSpec {
        id: "connections.test",
        class: CommandClass::Write,
        summary: "Test a connection: connect, check the host key, log in, disconnect; answers the method and the time",
    },
];

/// This group's [`super::Command`] variants, each after its id: `command.rs` gathers the
/// groups' lists into the enum, its serde names and [`super::Command::id`].
macro_rules! commands {
    ($next:ident, $rest:tt, { $($done:tt)* }) => {
        $next! { $rest, { $($done)*
            "connections.connect" => ConnectSession { id: ConnectionId },
            "connections.disconnect" => DisconnectSession { id: ConnectionId },
            "connections.test" => TestConnection { id: ConnectionId },
            "connections.key_setup" => KeySetup { id: ConnectionId },
            "connections.key_setup_answer" => KeySetupAnswer { question: u64, accept: bool },
            "connections.root_files" => GetRootFiles { id: ConnectionId },
            "connections.set_root_files" => SetRootFiles { id: ConnectionId, files: crate::RootFiles },
            "connections.session_prefs" => GetSessionPrefs { id: ConnectionId },
            "connections.set_session_prefs" => SetSessionPrefs {
                id: ConnectionId,
                prefs: SessionPrefs,
            },
        } }
    };
}
pub(super) use commands;

#[cfg(test)]
#[path = "sessions_tests.rs"]
mod tests;
