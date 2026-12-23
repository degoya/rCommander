//! `ask`: the questions a tree of files puts to the person while one of its calls runs
//! (RC-120-41).
//!
//! The host keeps what a plugin could make a nuisance of: at most [`MAX_QUESTIONS`] questions a
//! call, their codes in the plugin's own namespace and their placeholders cut and cleaned as in a
//! failure, at most [`MAX_CHOICES`] options, and at most [`ASK_TIME_BUDGET`] of the person's time a
//! call. That time is credited back to the call's deadline as the wait of `http` is (RC-080-69).
//! A question over a limit is not put; the plugin is answered as when nobody can answer.

use std::{
    future::Future,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

use rc_plugin_api::filesystem::{MAX_CHOICES, Prompt};

use super::Asker;
use crate::{
    bindings::filesystem_world::rcommander::plugin::ask,
    failure::readable,
    runtime::PluginStoreState,
    viewer::{plugin_code, plugin_params},
};

/// The most questions one call may put.
pub(super) const MAX_QUESTIONS: u32 = 8;
/// The most of the person's time one call may take; a question still open then is taken back.
pub(super) const ASK_TIME_BUDGET: Duration = Duration::from_secs(5 * 60);
/// How often an open question looks at the caller's flag: no guest code runs meanwhile, so the
/// epoch does not.
const CANCEL_POLL: Duration = Duration::from_millis(50);
/// Longest text a plugin may offer as the answer.
const MAX_DEFAULT_CHARS: usize = 512;

/// Who answers the running call's questions, and what is left of its limits.
pub(crate) struct Questions {
    asker: Arc<dyn Asker>,
    asked: u32,
    left: Duration,
}

impl Questions {
    pub(crate) fn new(asker: Arc<dyn Asker>) -> Self {
        Self::within(asker, ASK_TIME_BUDGET)
    }

    /// [`Self::new`] with `left` of the person's time.
    fn within(asker: Arc<dyn Asker>, left: Duration) -> Self {
        Self {
            asker,
            asked: 0,
            left,
        }
    }
}

impl PluginStoreState {
    /// Counts one more question; `None` when the call may put none.
    fn admit_question(&mut self) -> Option<Arc<dyn Asker>> {
        if self.cancelled() {
            return None;
        }
        let questions = self.questions.as_mut()?;
        if questions.asked >= MAX_QUESTIONS || questions.left.is_zero() {
            return None;
        }
        questions.asked += 1;
        Some(Arc::clone(&questions.asker))
    }

    /// Waits for `answer` as long as the call's time for questions lasts and nobody stopped the
    /// call, and gives the wait back to the call's deadline. An answer that does not come is
    /// dropped, which is how the asker learns that its question is over.
    async fn wait_for<T: Send>(&mut self, answer: impl Future<Output = T> + Send) -> Option<T> {
        let left = self
            .questions
            .as_ref()
            .map_or(Duration::ZERO, |questions| questions.left);
        let cancel = self.cancel_flag();
        let stopped = async move {
            while !cancel.load(Ordering::Relaxed) {
                tokio::time::sleep(CANCEL_POLL).await;
            }
        };
        let started = Instant::now();
        let answer = tokio::select! {
            biased;
            answer = answer => Some(answer),
            () = stopped => None,
            () = tokio::time::sleep(left) => None,
        };
        let taken = started.elapsed().min(left);
        self.credit_host_time(taken);
        if let Some(questions) = &mut self.questions {
            questions.left = left - taken;
        }
        answer
    }
}

/// A plugin's prompt made safe to show; `None` when its code is none of a plugin's.
fn prompt(raw: ask::Prompt) -> Option<Prompt> {
    plugin_code(&raw.code).then(|| Prompt {
        code: raw.code,
        params: plugin_params(raw.params),
    })
}

impl ask::Host for PluginStoreState {
    async fn confirm(&mut self, question: ask::Prompt) -> bool {
        let Some(asker) = self.admit_question() else {
            return false;
        };
        let Some(question) = prompt(question) else {
            return false;
        };
        self.wait_for(asker.confirm(question)).await == Some(true)
    }

    async fn choice(&mut self, question: ask::Prompt, options: Vec<ask::Prompt>) -> Option<u32> {
        let asker = self.admit_question()?;
        if options.is_empty() || options.len() > MAX_CHOICES {
            return None;
        }
        let question = prompt(question)?;
        let options: Vec<Prompt> = options.into_iter().map(prompt).collect::<Option<_>>()?;
        let offered = options.len();
        self.wait_for(asker.choice(question, options))
            .await
            .flatten()
            .filter(|chosen| usize::try_from(*chosen).is_ok_and(|chosen| chosen < offered))
    }

    async fn text(&mut self, question: ask::Prompt, default: Option<String>) -> Option<String> {
        let asker = self.admit_question()?;
        let question = prompt(question)?;
        let default = default.map(|default| readable(&default, MAX_DEFAULT_CHARS));
        self.wait_for(asker.text(question, default)).await.flatten()
    }
}

#[cfg(test)]
#[path = "questions_tests.rs"]
mod tests;
