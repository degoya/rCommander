//! A plugin's codes as the texts of its question: its own locales, the placeholders filled in
//! once, and nothing in them that could pass for something else - one line, no control, direction
//! or zero-width characters, cut to a length.

use std::{collections::BTreeMap, path::Path};

use rc_plugin_api::filesystem::Prompt;

use super::{Asked, MAX_PLUGIN_ANSWER_CHARS, PluginQuestionKind};
use crate::compare::structure::plugin_codes;

/// How many characters of a plugin's name, a question, an option and one placeholder are shown.
const MAX_NAME_CHARS: usize = 80;
pub(super) const MAX_QUESTION_CHARS: usize = 1000;
pub(super) const MAX_OPTION_CHARS: usize = 200;
const MAX_PARAM_CHARS: usize = 300;

/// The name and the texts of the plugin that asks.
#[derive(Clone)]
pub(super) struct Texts {
    pub(super) name: String,
    /// By code: the window's language over English.
    pub(super) codes: BTreeMap<String, String>,
}

impl Texts {
    pub(super) async fn read(name: &str, locales: &Path, language: &str) -> Self {
        let mut codes = plugin_codes(locales, "en").await;
        if language != "en" {
            codes.extend(plugin_codes(locales, language).await);
        }
        Self {
            name: name.to_owned(),
            codes,
        }
    }

    /// The plugin's name, its question and what it asks, as the dialog shows them.
    pub(super) fn question(
        &self,
        question: &Prompt,
        asked: &Asked,
    ) -> (String, Option<String>, PluginQuestionKind) {
        let kind = match asked {
            Asked::Confirm => PluginQuestionKind::Confirm,
            Asked::Choice(options) => PluginQuestionKind::Choice {
                options: options
                    .iter()
                    .map(|option| self.text(option, MAX_OPTION_CHARS))
                    .collect(),
            },
            Asked::Text(default) => PluginQuestionKind::Text {
                default: typed(default.as_deref().unwrap_or_default()),
            },
        };
        let name = clean(&self.name, MAX_NAME_CHARS);
        (name, self.text(question, MAX_QUESTION_CHARS), kind)
    }

    /// The text of `prompt`; `None` for an unknown code or one that shows nothing.
    fn text(&self, prompt: &Prompt, max: usize) -> Option<String> {
        let shown = clean(&fill(self.codes.get(&prompt.code)?, &prompt.params), max);
        (!shown.is_empty()).then_some(shown)
    }
}

/// `text` with each `{param}` filled in, once from left to right: a value that looks like a
/// placeholder stays what it is, as does a placeholder without a value.
fn fill(text: &str, params: &[(String, String)]) -> String {
    let mut filled = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('{') {
        filled.push_str(&rest[..at]);
        rest = &rest[at..];
        let value = rest.find('}').and_then(|end| {
            let (_, value) = params.iter().find(|(key, _)| *key == rest[1..end])?;
            Some((end, value))
        });
        if let Some((end, value)) = value {
            filled.push_str(&clean(value, MAX_PARAM_CHARS));
            rest = &rest[end + 1..];
        } else {
            filled.push('{');
            rest = &rest[1..];
        }
    }
    filled.push_str(rest);
    filled
}

/// `text` on one line: white space of any kind as one space, characters nobody sees left out, at
/// most `max` characters and then an ellipsis.
pub(super) fn clean(text: &str, max: usize) -> String {
    let mut shown = String::new();
    let mut count = 0;
    let mut gap = false;
    for c in text.chars() {
        if c.is_whitespace() {
            gap = count > 0;
            continue;
        }
        if rc_rename::invisible(c) {
            continue;
        }
        if count + usize::from(gap) >= max {
            shown.push('\u{2026}');
            break;
        }
        if std::mem::take(&mut gap) {
            shown.push(' ');
            count += 1;
        }
        shown.push(c);
        count += 1;
    }
    shown
}

/// What a text field holds at first: characters nobody sees left out, cut to what it takes.
pub(super) fn typed(text: &str) -> String {
    text.chars()
        .filter(|c| !rc_rename::invisible(*c))
        .take(MAX_PLUGIN_ANSWER_CHARS)
        .collect()
}

#[cfg(test)]
#[path = "ask_text_tests.rs"]
mod tests;
