//! The questions a tree of files may put to the person: the seam between `interface ask` and the
//! dialog (RC-120-41).

use async_trait::async_trait;
use rc_plugin_api::filesystem::Prompt;

/// Who answers a plugin's questions during one call. The sandbox calls it with a prompt whose
/// count, code and placeholders it has checked, waits for the answer and gives the person's time
/// back to the call's limit; the plugin's text in the window's language, the dialog and "one at a
/// time per plugin" are the implementor's.
///
/// A question that is over before it is answered - the call was stopped, its five minutes for
/// questions ran out - is taken back by dropping the returned future: a dialog still open for it
/// closes then.
#[async_trait]
pub trait Asker: Send + Sync {
    /// `false` when dismissed or when nobody can answer.
    async fn confirm(&self, question: Prompt) -> bool;
    /// The index into `options`; `None` when dismissed or when nobody can answer.
    async fn choice(&self, question: Prompt, options: Vec<Prompt>) -> Option<u32>;
    /// The text typed; `None` when dismissed or when nobody can answer.
    async fn text(&self, question: Prompt, default: Option<String>) -> Option<String>;
}

/// For a call made for MCP, a background check or a job without a window: nobody answers.
#[derive(Clone, Copy, Debug, Default)]
pub struct NobodyAsks;

#[async_trait]
impl Asker for NobodyAsks {
    async fn confirm(&self, _question: Prompt) -> bool {
        false
    }

    async fn choice(&self, _question: Prompt, _options: Vec<Prompt>) -> Option<u32> {
        None
    }

    async fn text(&self, _question: Prompt, _default: Option<String>) -> Option<String> {
        None
    }
}
