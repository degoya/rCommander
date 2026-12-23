//! The installed plugins (RC-100-09, `docs/plugins.md` "MCP"): listing is a read; everything
//! that decides which foreign code runs is the window's alone.

use super::{CommandClass, CommandSpec};

/// This group's rows, sorted by id.
pub(super) const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "plugins.answer",
        class: CommandClass::GuiOnly,
        summary: "Answer the question an installed file-system or connection plugin asks",
    },
    CommandSpec {
        id: "plugins.disable",
        class: CommandClass::GuiOnly,
        summary: "Switch an installed plugin off; it is listed but never runs",
    },
    CommandSpec {
        id: "plugins.enable",
        class: CommandClass::GuiOnly,
        summary: "Switch an installed plugin on again",
    },
    CommandSpec {
        id: "plugins.install",
        class: CommandClass::GuiOnly,
        summary: "Install a .rcplug package after its preview, confirming an unknown signing key by its fingerprint",
    },
    CommandSpec {
        id: "plugins.list",
        class: CommandClass::Read,
        summary: "The installed plugins: versions, kind, switch, suspension, permissions and signing key; one plugin with its latest calls",
    },
    CommandSpec {
        id: "plugins.preview",
        class: CommandClass::GuiOnly,
        summary: "What a .rcplug package is before it is installed: name, version, author, claimed files, permissions, key standing",
    },
    CommandSpec {
        id: "plugins.remove",
        class: CommandClass::GuiOnly,
        summary: "Remove one installed version of a plugin; refused while an open viewer uses it",
    },
    CommandSpec {
        id: "plugins.remove_old",
        class: CommandClass::GuiOnly,
        summary: "List the old installed plugin versions (not running or not verifying), or remove the confirmed ones still old; one an open viewer uses stays",
    },
    CommandSpec {
        id: "plugins.resume",
        class: CommandClass::GuiOnly,
        summary: "Let a plugin suspended after repeated failures run again",
    },
    CommandSpec {
        id: "plugins.revoke_digest",
        class: CommandClass::GuiOnly,
        summary: "Withdraw one installed plugin version by its content digest, with an optional reason; no document opens with it again and it never loads again (one already open keeps its session)",
    },
    CommandSpec {
        id: "plugins.revoke_key",
        class: CommandClass::GuiOnly,
        summary: "Revoke a confirmed plugin signing key by its fingerprint; no document opens with a plugin signed by it again and none of them loads again (one already open keeps its session)",
    },
    CommandSpec {
        id: "plugins.rollback",
        class: CommandClass::GuiOnly,
        summary: "Run the previous installed version of a plugin instead of the current one",
    },
];

/// This group's [`super::Command`] variants, each after its id: `command.rs` gathers the
/// groups' lists into the enum, its serde names and [`super::Command::id`].
macro_rules! commands {
    ($next:ident, $rest:tt, { $($done:tt)* }) => {
        $next! { $rest, { $($done)*
            /// Answers the question of a plugin the window shows (RC-120-41); one that ended
            /// meanwhile, or that the answer does not fit, is `plugin_question_not_found`.
            "plugins.answer" => AnswerPluginQuestion {
                question: u64,
                answer: crate::plugins::PluginAnswer,
            },
            "plugins.disable" => DisablePlugin {
                /// The plugin's id (a UUIDv7).
                id: String,
            },
            "plugins.enable" => EnablePlugin {
                id: String,
            },
            /// Installs the package the person previewed; `fingerprint` confirms the signing key
            /// the preview showed, when nobody trusted it yet; `digest` is the preview's SHA-256 of
            /// the file, so a package swapped after the preview is refused (RC-080-53).
            "plugins.install" => InstallPlugin {
                path: String,
                #[serde(default)]
                fingerprint: Option<String>,
                digest: String,
            },
            "plugins.list" => ListPlugins {
                /// Only this plugin, with its latest calls.
                #[serde(default)]
                id: Option<String>,
            },
            "plugins.preview" => PreviewPlugin {
                path: String,
            },
            "plugins.remove" => RemovePlugin {
                id: String,
                version: String,
            },
            /// Without `versions`, what "Remove old versions..." would remove (RC-110-55); with
            /// the versions the person confirmed from that list, removes those still old.
            "plugins.remove_old" => RemoveOldPlugins {
                #[serde(default)]
                versions: Option<Vec<PluginVersionRef>>,
            },
            "plugins.resume" => ResumePlugin {
                id: String,
            },
            /// Withdraws the installed `version` of plugin `id` by its content digest
            /// (RC-120-25); `reason` is kept beside the digest.
            "plugins.revoke_digest" => RevokePluginDigest {
                id: String,
                version: String,
                #[serde(default)]
                reason: Option<String>,
            },
            /// Revokes the confirmed signing key with this fingerprint (RC-120-25).
            "plugins.revoke_key" => RevokePluginKey {
                fingerprint: String,
            },
            "plugins.rollback" => RollbackPlugin {
                id: String,
            },
        } }
    };
}
pub(super) use commands;
