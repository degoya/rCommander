//! A content plugin's field as a tool names it, `<prefix>.<field>[.<unit>]` (RC-130-03,
//! RC-130-04): found among the fields the enabled plugins offer, or refused with
//! `plugin_field_unknown` and the names there are.

use rc_engine::{
    Engine, PluginField,
    columns::{ContentCatalogue, ContentPluginInfo},
};
use rmcp::model::CallToolResult;

use crate::answer::error_result;

/// The most fields a refusal names.
const NAMED_MAX: usize = 40;

/// The field `name`; the refusal when no enabled plugin has it.
pub(crate) async fn named(engine: &Engine, name: &str) -> Result<PluginField, CallToolResult> {
    let catalogue = engine.content_plugins().await;
    find(&catalogue, name)
}

/// [`named`] among the fields of `catalogue`.
pub(crate) fn find(
    catalogue: &ContentCatalogue,
    name: &str,
) -> Result<PluginField, CallToolResult> {
    catalogue.named(name).ok_or_else(|| {
        let mut offered: Vec<String> = catalogue.plugins.iter().flat_map(names).collect();
        offered.retain(|name| catalogue.named(name).is_some());
        let more = offered.len() > NAMED_MAX;
        offered.truncate(NAMED_MAX);
        let offered = match (offered.is_empty(), more) {
            (true, _) => "no enabled content plugin offers one".to_owned(),
            (false, false) => format!("there are {}", offered.join(", ")),
            (false, true) => format!("there are {} and more", offered.join(", ")),
        };
        error_result(
            "plugin_field_unknown",
            &format!(
                "no enabled plugin has this field, written <prefix>.<field>[.<unit>]; {offered}"
            ),
        )
    })
}

/// How the fields of `plugin` are written, one name per unit.
fn names(plugin: &ContentPluginInfo) -> Vec<String> {
    let mut names = Vec::new();
    for field in &plugin.fields {
        let name = format!("{}.{}", plugin.prefix, field.key);
        if field.units.is_empty() {
            names.push(name);
        } else {
            names.extend(
                field
                    .units
                    .iter()
                    .map(|unit| format!("{name}.{}", unit.key)),
            );
        }
    }
    names
}

#[cfg(test)]
#[path = "plugin_field_tests.rs"]
pub(crate) mod tests;
