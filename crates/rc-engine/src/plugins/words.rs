//! A plugin's own failure codes as its texts (RC-120-41): looked up in the locales of its installed
//! version in the window's language, English standing in, the placeholders filled in once, and
//! nothing in them that could pass for something else - one line, no control, direction or
//! zero-width characters, cut to a length. The window, a job, the log and MCP show them with the
//! plugin's name ([`PluginWords`]).

use std::{collections::BTreeMap, path::Path};

use rc_plugin_types::Failure;
use rc_vfs::PluginWords;

use crate::compare::structure::plugin_codes;

pub(crate) const MAX_NAME_CHARS: usize = 80;
pub(crate) const MAX_TEXT_CHARS: usize = 400;
const MAX_PARAM_CHARS: usize = 200;

/// What the plugin `name` with its texts in `locales` says of `failure`; `None` for a failure
/// without a code, a code of the host's and one without a text.
pub(crate) async fn words_of(
    failure: &Failure,
    name: &str,
    locales: &Path,
    language: &str,
) -> Option<PluginWords> {
    let code = failure.code().filter(|code| !hosts(code))?;
    let mut texts = plugin_codes(locales, language).await;
    let text = match texts.remove(code) {
        Some(text) => text,
        // Its catalogue in this language lacks the text.
        None => plugin_codes(locales, "en").await.remove(code)?,
    };
    words(name, &text, &failure.params)
}

/// Whether `code` is the host's: no plugin's text stands in for one of its own.
pub(crate) fn hosts(code: &str) -> bool {
    code.starts_with("plugin_")
}

pub(crate) fn words(
    name: &str,
    text: &str,
    params: &BTreeMap<String, String>,
) -> Option<PluginWords> {
    let text = shown(&filled(text, params), MAX_TEXT_CHARS);
    (!text.is_empty()).then(|| PluginWords {
        plugin: shown(name, MAX_NAME_CHARS),
        text,
    })
}

/// `text` with each `{param}` filled in, once: a value that looks like a placeholder stays what
/// it is, and so does a placeholder without a value.
fn filled(text: &str, params: &BTreeMap<String, String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let value = after
            .split_once('}')
            .and_then(|(name, behind)| Some((params.get(name)?, behind)));
        if let Some((value, behind)) = value {
            out.push_str(&shown(value, MAX_PARAM_CHARS));
            rest = behind;
        } else {
            out.push('{');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// `text` on one line without what nobody sees, at most `max` characters and an ellipsis.
pub(crate) fn shown(text: &str, max: usize) -> String {
    let visible: String = text
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !rc_rename::invisible(*c))
        .collect();
    let line = visible.split(' ').filter(|word| !word.is_empty());
    let line = line.collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max {
        return line;
    }
    line.chars().take(max).chain(['\u{2026}']).collect()
}

#[cfg(test)]
#[path = "words_tests.rs"]
mod tests;
