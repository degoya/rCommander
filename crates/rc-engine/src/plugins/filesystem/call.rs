//! One call into a tree, run as a task of its own.
//!
//! A call into a plugin whose future is dropped takes its store with it, and with the store all a
//! tree in memory held. So the call never runs in its caller's future: whoever gives up - a folder
//! left, a job cancelled - only lets go of the answer. The call is then told through its `abandoned`
//! flag, which the streams it reads and writes fail on, and has [`super::pool::Times::grace`] to
//! end by itself before the store's cancel flag stops it.

use std::{
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
};

use futures_util::future::BoxFuture;
use rc_plugin_host::{Asker, codes};
use rc_plugin_types::{Failure, FailureKind};
use rc_vfs::PluginWords;
use tokio::sync::oneshot;

use super::{
    pool::{Pool, Urgency},
    store::Store,
};

/// Why a call failed, with the plugin's own words where it has some.
#[derive(Debug)]
pub(super) struct Refusal {
    pub(super) failure: Failure,
    pub(super) said: Option<Box<PluginWords>>,
    /// The code of a refusal of the engine's own; it stands before what the call answered.
    pub(super) engine: Option<&'static str>,
}

impl Refusal {
    pub(super) fn of_engine(code: &'static str) -> Self {
        Self {
            failure: Failure::new(FailureKind::Other),
            said: None,
            engine: Some(code),
        }
    }
}

/// The host's refusals and the engine's: nobody says more of them.
impl From<Failure> for Refusal {
    fn from(failure: Failure) -> Self {
        Self {
            failure,
            said: None,
            engine: None,
        }
    }
}

/// A running call: a future of its answer.
pub(super) struct Call<T> {
    answer: oneshot::Receiver<Result<T, Refusal>>,
    /// Dropped with the call: nobody waits any more.
    _alive: oneshot::Sender<()>,
}

impl<T> Future for Call<T> {
    type Output = Result<T, Refusal>;

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.answer).poll(context).map(|answer| {
            // No answer: the task died of a panic, which the runtime reported.
            answer.unwrap_or_else(|_| {
                Err(Failure::coded(FailureKind::Other, codes::PLUGIN_HOST_FAILED).into())
            })
        })
    }
}

/// Runs `work` on the next store of `pool`; `asker` answers what the plugin asks meanwhile.
/// `abandoned` goes up when the [`Call`] is dropped before its answer.
pub(super) fn start<T, W>(
    pool: &Arc<Pool>,
    asker: Arc<dyn Asker>,
    urgency: Urgency,
    abandoned: Arc<AtomicBool>,
    work: W,
) -> Call<T>
where
    T: Send + 'static,
    W: for<'a> FnOnce(&'a mut dyn Store, &'a Arc<dyn Asker>) -> BoxFuture<'a, Result<T, Failure>>
        + Send
        + 'static,
{
    let (answered, answer) = oneshot::channel();
    let (alive, mut left) = oneshot::channel::<()>();
    let pool = Arc::clone(pool);
    tokio::spawn(async move {
        let held = tokio::select! {
            biased;
            _ = &mut left => return,
            held = pool.take(urgency) => held,
        };
        let mut held = match held {
            Ok(held) => held,
            Err(refusal) => {
                let _ = answered.send(Err(refusal));
                return;
            }
        };
        let cancel = Arc::clone(&held.cancel);
        let result = {
            let mut call = work(held.store(), &asker);
            tokio::select! {
                result = &mut call => result,
                _ = &mut left => {
                    abandoned.store(true, Ordering::Relaxed);
                    match tokio::time::timeout(pool.times.grace, &mut call).await {
                        Ok(result) => result,
                        Err(_) => {
                            cancel.store(true, Ordering::Relaxed);
                            call.await
                        }
                    }
                }
            }
        };
        held.ended(result.is_ok());
        // Before the answer: the caller's next call finds the store again.
        held.give_back();
        let result = match result {
            Ok(answer) => Ok(answer),
            Err(failure) => {
                let engine = pool.opener.judged(&failure).await;
                if engine.is_some() {
                    pool.retire();
                }
                Err(Refusal {
                    said: pool.opener.said(&failure).await.map(Box::new),
                    failure,
                    engine,
                })
            }
        };
        let _ = answered.send(result);
    });
    Call {
        answer,
        _alive: alive,
    }
}
