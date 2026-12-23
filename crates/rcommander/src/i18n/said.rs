//! A failure as the window shows it where a plugin says what went wrong (RC-120-41): the plugin's
//! own words, always behind its name, so they never pass for rCommander's.
//!
//! The window's messages carry a failure as its code, a `&'static str`, and [`super::error_text`]
//! shows a text that is no code as it is. [`shown`] keeps to that: a plugin's words become such a
//! text, each kept once and at most [`MOST`] of them in a run; past that the code's text stands
//! alone.

use std::{collections::HashSet, sync::Mutex};

use rc_engine::EngineError;
use rc_vfs::PluginWords;

use super::t;
use crate::recover::LockOrRecover as _;

/// How many different texts one run keeps: a plugin that never says the same twice must not fill
/// the memory.
const MOST: usize = 256;

static KEPT: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);

/// What the window's messages carry for `error`: its code, or the plugin's words with its name.
pub fn shown(error: &EngineError) -> &'static str {
    error
        .plugin_words()
        .and_then(|words| kept(text(words)))
        .unwrap_or_else(|| error.code())
}

/// The text of a job's failure: its `code`'s, or what the plugin `said` with its name.
pub fn failure_text(code: &str, said: Option<&PluginWords>) -> String {
    said.map_or_else(|| super::error_text(code), text)
}

fn text(words: &PluginWords) -> String {
    t!("plugin.said", plugin = words.plugin, text = words.text)
}

fn kept(text: String) -> Option<&'static str> {
    let mut kept = KEPT.lock_or_recover("i18n.said");
    let kept = kept.get_or_insert_default();
    if let Some(&known) = kept.get(text.as_str()) {
        return Some(known);
    }
    if kept.len() >= MOST {
        return None;
    }
    let text: &'static str = Box::leak(text.into_boxed_str());
    kept.insert(text);
    Some(text)
}

#[cfg(test)]
#[path = "said_tests.rs"]
mod tests;
