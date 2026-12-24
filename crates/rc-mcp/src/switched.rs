//! Tools that exist only while the person has their setting switched on: Code Mode's
//! (`mcp.code_mode`, RC-120-10) and the virus check's (`scan.enabled`, RC-130-63). Off, a tool is
//! left out of `tools/list` and of `code_api`, and a call of it - a program's too - answers that
//! it is off. The settings are read with each request, so a switch holds at once.

use rmcp::model::{CallToolResult, Tool};

use crate::{answer::error_result, code_mode, gate_settings::GateSettings};

/// The tool that checks files for viruses.
pub(crate) const SCAN_TOOL: &str = "files_scan";

/// The refusal of a call of `tool` whose setting is off.
pub(crate) fn refuse_off(tool: &str, settings: &GateSettings) -> Option<CallToolResult> {
    if code_mode::is_code_tool(tool) && !settings.code_mode {
        return Some(code_mode::refuse_off());
    }
    (tool == SCAN_TOOL && !settings.scan).then(|| {
        error_result(
            "scan_off",
            "the virus check is switched off; the person switches it on in rCommander's settings, \
             page Programs",
        )
    })
}

/// `tools` without those that are off; settings that cannot be read are off.
pub(crate) fn listed(tools: Vec<Tool>, settings: Option<&GateSettings>) -> Vec<Tool> {
    let on = |tool: &str| match settings {
        Some(settings) => refuse_off(tool, settings).is_none(),
        None => !code_mode::is_code_tool(tool) && tool != SCAN_TOOL,
    };
    tools.into_iter().filter(|tool| on(&tool.name)).collect()
}
