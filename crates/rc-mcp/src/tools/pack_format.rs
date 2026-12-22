//! `archives_pack` asked for the format of an installed packer plugin (RC-120-40): the refusal
//! says that such archives are read and not written yet, where the check of the arguments
//! (`arguments.rs`) could only say that the format is none of its list. The tool's schema stays
//! what can be asked for with success, and nobody is asked to allow a call that cannot run.

use rc_engine::{Command, Engine, Outcome, PluginsOutcome};
use rmcp::model::CallToolResult;
use serde_json::{Map, Value};

use crate::answer::error_result;

/// The answer to a refused call of `tool` whose `format` is that of an installed packer plugin,
/// switched on or not; `None` leaves the refusal as it is.
pub(crate) async fn refuse_plugin_format(
    engine: &Engine,
    tool: &str,
    arguments: Option<&Map<String, Value>>,
) -> Option<CallToolResult> {
    if tool != "archives_pack" {
        return None;
    }
    let format = arguments?.get("format")?.as_str()?;
    let listed = engine.dispatch_mcp(Command::ListPlugins { id: None }).await;
    let Ok(Outcome::Plugins(outcome)) = listed else {
        return None;
    };
    let PluginsOutcome::List { plugins, .. } = *outcome else {
        return None;
    };
    plugins
        .iter()
        .filter_map(|plugin| plugin.packer.as_ref())
        .any(|packer| packer.format == format)
        .then(|| {
            error_result(
                "unsupported",
                &format!(
                    "{format} is the format of an installed packer plugin: rCommander reads such \
                     archives but does not write archives through plugins yet; nothing was done. \
                     Pack as zip, 7z, tar, tar_gz, tar_xz, tar_bz2 or tar_zst."
                ),
            )
        })
}

#[cfg(test)]
#[path = "pack_format_tests.rs"]
mod tests;
