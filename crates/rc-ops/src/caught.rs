//! A future whose panic is caught where it is awaited (RC-130-80): a job's task ends its job as
//! failed then, instead of dying and leaving it on "running" for ever.

use std::{
    future::{Future, poll_fn},
    panic::{AssertUnwindSafe, catch_unwind},
    task::Poll,
};

/// `work` to its end, or what it panicked with; [`crate::recover::LogPanic`] logs that. A future
/// that is dropped before its end - the runtime shuts down - is no panic: nothing comes back.
///
/// The unwinding has dropped what `work` owned. What it only borrowed is left as it was at the
/// panic, so the caller reads plain values of it and does not go on working with it.
///
/// `work` is on the heap: a job's future is large, and one inside the other they would not fit on
/// a worker thread's stack.
pub(crate) fn caught<F: Future>(work: F) -> impl Future<Output = std::thread::Result<F::Output>> {
    let mut work = Box::pin(work);
    poll_fn(
        move |context| match catch_unwind(AssertUnwindSafe(|| work.as_mut().poll(context))) {
            Ok(Poll::Pending) => Poll::Pending,
            Ok(Poll::Ready(done)) => Poll::Ready(Ok(done)),
            Err(panic) => Poll::Ready(Err(panic)),
        },
    )
}

#[cfg(test)]
#[path = "caught_tests.rs"]
mod tests;
