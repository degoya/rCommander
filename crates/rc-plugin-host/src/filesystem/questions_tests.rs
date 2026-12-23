//! The person's time for one call's questions: a budget, and an end when the call is stopped.

use std::{
    future::pending,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use async_trait::async_trait;
use rc_plugin_api::filesystem::Prompt;

use super::Questions;
use crate::{
    PluginLimits,
    bindings::filesystem_world::rcommander::plugin::ask::{self, Host as _},
    filesystem::Asker,
    runtime::{PluginStoreState, SandboxEngine},
};

/// A person who never answers; counts the questions put and those taken back.
#[derive(Default)]
struct Silent {
    put: AtomicU32,
    taken_back: Arc<AtomicU32>,
}

struct Open(Arc<AtomicU32>);

impl Drop for Open {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

#[async_trait]
impl Asker for Silent {
    async fn confirm(&self, _question: Prompt) -> bool {
        self.put.fetch_add(1, Ordering::Relaxed);
        let _open = Open(Arc::clone(&self.taken_back));
        pending().await
    }

    async fn choice(&self, _question: Prompt, _options: Vec<Prompt>) -> Option<u32> {
        pending().await
    }

    async fn text(&self, _question: Prompt, _default: Option<String>) -> Option<String> {
        pending().await
    }
}

fn store(cancel: &Arc<AtomicBool>) -> wasmtime::Store<PluginStoreState> {
    SandboxEngine::new(PluginLimits::default(), 1_000)
        .expect("sandbox")
        .create_store("test", "1.0.0", Arc::clone(cancel))
        .expect("store")
}

fn question() -> ask::Prompt {
    ask::Prompt {
        code: "tst.sure".to_owned(),
        params: Vec::new(),
    }
}

#[tokio::test]
async fn a_question_left_open_is_taken_back_and_no_other_is_put() {
    let silent = Arc::new(Silent::default());
    let asker: Arc<dyn Asker> = Arc::<Silent>::clone(&silent);
    let mut store = store(&Arc::new(AtomicBool::new(false)));
    let state = store.data_mut();
    state.questions = Some(Questions::within(asker, Duration::from_millis(100)));
    let started = Instant::now();
    assert!(!state.confirm(question()).await);
    assert!(started.elapsed() >= Duration::from_millis(100));
    assert_eq!(silent.taken_back.load(Ordering::Relaxed), 1);
    // The call's time for questions is used up.
    assert!(!state.confirm(question()).await);
    assert_eq!(silent.put.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn a_stopped_call_takes_its_question_back() {
    let silent = Arc::new(Silent::default());
    let asker: Arc<dyn Asker> = Arc::<Silent>::clone(&silent);
    let cancel = Arc::new(AtomicBool::new(false));
    let mut store = store(&cancel);
    let state = store.data_mut();
    state.questions = Some(Questions::new(asker));
    let raised = Arc::clone(&cancel);
    let stopper = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        raised.store(true, Ordering::Relaxed);
    });
    let started = Instant::now();
    assert!(!state.confirm(question()).await);
    assert!(started.elapsed() < Duration::from_secs(10));
    stopper.await.expect("the stopper");
    assert_eq!(silent.taken_back.load(Ordering::Relaxed), 1);
    // And while the flag is up none is put.
    assert!(!state.confirm(question()).await);
    assert_eq!(silent.put.load(Ordering::Relaxed), 1);
}

/// Between calls, and in the store of any other kind, there is nobody to ask.
#[tokio::test]
async fn without_a_running_call_nobody_is_asked() {
    let mut store = store(&Arc::new(AtomicBool::new(false)));
    let state = store.data_mut();
    assert!(!state.confirm(question()).await);
    assert_eq!(state.choice(question(), vec![question()]).await, None);
    assert_eq!(state.text(question(), None).await, None);
}
