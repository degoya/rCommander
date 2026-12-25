//! A file's stream under the speed limit: each read or write waits until what this stream moved
//! before is paid, moves a slice at most, and books it.

use std::{
    future::Future,
    io::{self, SeekFrom},
    pin::Pin,
    sync::Arc,
    task::{Context, Poll, ready},
};

use tokio::io::{AsyncRead, AsyncSeek, AsyncWrite, ReadBuf};

use super::{Due, SpeedLimit};
use crate::control::Control;

type Wait = Pin<Box<dyn Future<Output = ()> + Send>>;

/// The stream `inner` of a job steered by `control`.
pub(super) struct Limited<S> {
    inner: S,
    speed: Arc<SpeedLimit>,
    control: Control,
    /// The last slice, until it is paid.
    due: Option<Due>,
    /// The wait for it, while there is one.
    wait: Option<Wait>,
    /// How much a read or write that is under way was asked for: it is asked for the same again,
    /// whatever the limit is by then.
    asked: Option<usize>,
}

/// Waits until `due` is paid and the job is not paused; a cancel ends the wait, and the job sees it
/// itself.
async fn turn(speed: Arc<SpeedLimit>, control: Control, due: Option<Due>) {
    let wait = async {
        if let Some(due) = due {
            speed.settled(due).await;
        }
        control.checkpoint().await
    };
    let _ = control.or_cancel(wait).await;
}

impl<S> Limited<S> {
    pub(super) fn new(inner: S, speed: Arc<SpeedLimit>, control: Control) -> Self {
        Self {
            inner,
            speed,
            control,
            due: None,
            wait: None,
            asked: None,
        }
    }

    /// Ready when the stream may move its next slice. A paused job moves nothing: its share goes to
    /// the others.
    fn poll_turn(&mut self, context: &mut Context<'_>) -> Poll<()> {
        if self.wait.is_none() {
            if self.speed.rate() == 0 {
                self.due = None;
                return Poll::Ready(());
            }
            let due = self.due.take().filter(|due| !self.speed.is_paid(*due));
            if due.is_none() && !self.control.is_paused() {
                return Poll::Ready(());
            }
            let turn = turn(Arc::clone(&self.speed), self.control.clone(), due);
            self.wait = Some(Box::pin(turn));
        }
        if let Some(wait) = self.wait.as_mut() {
            ready!(wait.as_mut().poll(context));
            self.wait = None;
        }
        Poll::Ready(())
    }

    /// How many of `wanted` bytes the read or write now under way is asked for, once it may.
    fn poll_slice(&mut self, context: &mut Context<'_>, wanted: usize) -> Poll<usize> {
        let asked = match self.asked {
            Some(asked) => asked,
            None => {
                ready!(self.poll_turn(context));
                let asked = self.speed.slice().unwrap_or(usize::MAX);
                self.asked = Some(asked);
                asked
            }
        };
        Poll::Ready(asked.min(wanted))
    }

    /// The read or write under way moved `bytes`.
    fn moved(&mut self, bytes: usize) {
        self.asked = None;
        // One begun under a larger limit, or none, may move far more than a slice of today's. Its
        // whole cost would hold every stream still for many seconds: it pays for a slice.
        let most = self.speed.slice().unwrap_or(usize::MAX);
        self.due = self.speed.book(bytes.min(most));
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Limited<S> {
    fn poll_read(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let wanted = buffer.remaining();
        let slice = ready!(this.poll_slice(context, wanted));
        let before = buffer.filled().len();
        let read = if slice == wanted {
            ready!(Pin::new(&mut this.inner).poll_read(context, buffer))
        } else {
            let mut part = ReadBuf::new(buffer.initialize_unfilled_to(slice));
            let read = ready!(Pin::new(&mut this.inner).poll_read(context, &mut part));
            let filled = part.filled().len();
            buffer.advance(filled);
            read
        };
        this.moved(buffer.filled().len() - before);
        Poll::Ready(read)
    }
}

impl<S: AsyncSeek + Unpin> AsyncSeek for Limited<S> {
    fn start_seek(self: Pin<&mut Self>, position: SeekFrom) -> io::Result<()> {
        Pin::new(&mut self.get_mut().inner).start_seek(position)
    }

    fn poll_complete(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<u64>> {
        Pin::new(&mut self.get_mut().inner).poll_complete(context)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Limited<S> {
    fn poll_write(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        let slice = ready!(this.poll_slice(context, bytes.len()));
        let written = ready!(Pin::new(&mut this.inner).poll_write(context, &bytes[..slice]));
        this.moved(*written.as_ref().unwrap_or(&0));
        Poll::Ready(written)
    }

    fn poll_flush(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(context)
    }

    /// The last slice is paid before the file is closed, so many small files keep the pace too.
    fn poll_shutdown(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        ready!(this.poll_turn(context));
        Pin::new(&mut this.inner).poll_shutdown(context)
    }
}

#[cfg(test)]
#[path = "stream_tests.rs"]
mod tests;
