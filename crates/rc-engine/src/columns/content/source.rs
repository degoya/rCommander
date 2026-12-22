//! What the plugin columns ask a content plugin through. The plugin runtime is one side of it
//! (`plugins/content.rs`), a fake the other: the lane, the cache and the sort are tested without
//! a component.

use std::sync::{Arc, atomic::AtomicBool};

use async_trait::async_trait;
use rc_plugin_api::content::Answer;

use super::ContentCatalogue;
use crate::{Engine, viewer::FileWindow};

/// Why a file was not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReadError {
    /// It was told to stop.
    Stopped,
    /// The plugin failed as a whole; the code of its failure.
    Failed(&'static str),
}

/// A file handed to a plugin: its bytes and its name, never its folder.
pub(crate) struct ContentFile {
    pub(crate) window: Arc<FileWindow>,
    pub(crate) name: String,
}

/// The content plugins there are.
#[async_trait]
pub(crate) trait ContentSource: Send + Sync {
    /// What the enabled plugins offer; `None` while the engine does not know its plugins yet.
    async fn catalogue(&self, engine: &Engine) -> Option<ContentCatalogue>;

    /// The plugin `id` ready to read the files of one folder.
    async fn open(&self, engine: &Engine, id: &str) -> Result<Box<dyn ContentReader>, ReadError>;

    /// The plugins changed: nothing built so far is used again.
    fn forget(&self);
}

/// One plugin reading the files of one folder.
#[async_trait]
pub(crate) trait ContentReader: Send {
    /// One checked answer per `wanted` pair of a field's and its unit's index, in their order.
    /// `slow`: a value may take its time; without it a slow one is [`Answer::Delayed`]. `stop`
    /// raised ends the call.
    async fn get(
        &mut self,
        file: &ContentFile,
        wanted: &[(u32, u32)],
        slow: bool,
        stop: &Arc<AtomicBool>,
    ) -> Result<Vec<Answer>, ReadError>;
}
