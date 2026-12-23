//! What a secret source says of its failure (RC-130-11): the text its own locales have for its
//! code, as a file-system plugin's (`plugins/words.rs`), for the window and MCP.
//!
//! A call that hands out a secret keeps none of the plugin's parameters (`rc-plugin-host`,
//! `secrets/mod.rs`): its text is told with an ellipsis for each. Of a search or a test the host
//! masked the source's access in them; every secret this process knows is taken out here as well.

use rc_plugin_types::Failure;
use rc_vfs::PluginWords;

use super::LoadedSource;
use crate::{Engine, plugins::words::words_of};

/// `text` with an ellipsis for each `{name}` that got no value.
fn without_placeholders(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let name = after.split_once('}').filter(|(name, _)| {
            !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        });
        if let Some((_, behind)) = name {
            out.push('\u{2026}');
            rest = behind;
        } else {
            out.push('{');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// The code a failure is told under: the host's own, and the plugin's while its locales have a
/// text for it (`words`); anything else a plugin names itself stays unsaid. The host's codes hold
/// no dot, a plugin's always do.
pub(super) fn told_code(failure: &Failure, words: Option<&PluginWords>) -> String {
    match failure.code() {
        Some(code) if words.is_some() || !code.contains('.') => code.to_owned(),
        _ => "plugin_failed".to_owned(),
    }
}

impl Engine {
    /// `source`'s own text for `failure`, in the window's language; `None` for a code of the
    /// host's and one without a text.
    pub(super) async fn source_words(
        &self,
        source: &LoadedSource,
        failure: &Failure,
    ) -> Option<Box<PluginWords>> {
        let locales = source.locales.as_deref()?;
        let mut failure = failure.clone();
        // Before the cut of a long value: half a secret is known to nobody.
        for value in failure.params.values_mut() {
            self.scrub_in_place(value);
        }
        let language = self.fields_language().await;
        let mut words = words_of(&failure, &source.name, locales, &language).await?;
        self.scrub_in_place(&mut words.text);
        words.text = without_placeholders(&words.text);
        Some(Box::new(words))
    }

    fn scrub_in_place(&self, text: &mut String) {
        if let Some(scrubbed) = self.scrub_secrets(text) {
            *text = scrubbed;
        }
    }
}

#[cfg(test)]
#[path = "said_tests.rs"]
mod tests;
