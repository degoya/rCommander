//! The SSH back end (RC-060-03): a session channel of an SSH connection with a pseudo-terminal
//! and a shell on it (`rc_remote::ssh::start_pty_shell` asked for both).
//!
//! Two tasks per channel. The reader turns the channel's messages into [`BackendEvent`]s: data
//! (and stderr, which a PTY merges anyway) as output, the exit status kept for the end, the
//! channel's close - or the connection's end - as [`BackendEvent::Exited`]. The writer sends
//! what [`TermBackend`] queued - at most [`INPUT_QUEUE`] writes, a write past them is refused
//! (RC-080-65) -: input as data, a size as `window-change`, the end as EOF and close. What is
//! queued when the terminal asks for the end has [`CLOSE_GRACE`] to go out, for a program that
//! reads nothing leaves the channel no window to send in (RC-130-44). A server that never answers
//! the close is given [`CLOSE_GRACE`] too; the reader then ends by itself. Whatever keeps the connection counted as in use (the engine's channel lease) is
//! held by the reader and dropped when the channel is done.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use russh::{Channel, ChannelMsg, ChannelReadHalf, ChannelWriteHalf, client::Msg};
use tokio::{
    sync::{mpsc, watch},
    time::Instant,
};

use crate::{BackendEvent, INPUT_QUEUE, Spawned, TermBackend, TermError, TermSize};

/// A session channel of an SSH client connection.
pub type SshTermChannel = Channel<Msg>;

/// Output chunks in flight between the reader and the session before the reader waits.
const OUTPUT_QUEUE: usize = 64;

/// How long the writer sends what is still queued once the terminal asked for the end, and how
/// long the reader then waits for the server's close.
const CLOSE_GRACE: Duration = Duration::from_secs(3);

/// What the writer sends.
enum Input {
    Bytes(Vec<u8>),
    Resize(TermSize),
}

struct SshBackend {
    input: mpsc::Sender<Input>,
    /// Set by [`TermBackend::shutdown`]: the writer sends what is queued, then the end. Apart
    /// from the queue, so a full one never loses it.
    close: watch::Sender<bool>,
    ended: Arc<AtomicBool>,
}

impl SshBackend {
    fn send(&self, input: Input) -> Result<(), TermError> {
        if self.ended.load(Ordering::SeqCst) || *self.close.borrow() {
            return Err(TermError::Exited);
        }
        self.input.try_send(input).map_err(|error| match error {
            mpsc::error::TrySendError::Full(_) => TermError::InputFull,
            mpsc::error::TrySendError::Closed(_) => TermError::Exited,
        })
    }
}

impl TermBackend for SshBackend {
    fn write(&self, bytes: Vec<u8>) -> Result<(), TermError> {
        self.send(Input::Bytes(bytes))
    }

    fn resize(&self, size: TermSize) -> Result<(), TermError> {
        self.send(Input::Resize(size))
    }

    fn shutdown(&self) {
        // A writer that is gone has closed the channel already.
        self.close.send_replace(true);
    }
}

/// Drives `channel`, which has a PTY and a shell, as a terminal back end; `keep` lives until the
/// channel is done. Runs its tasks on the current tokio runtime.
///
/// # Panics
///
/// Outside a tokio runtime.
#[must_use]
pub fn spawn_ssh<K: Send + 'static>(channel: SshTermChannel, keep: K) -> Spawned {
    let (reader, writer) = channel.split();
    let (events, received) = mpsc::channel(OUTPUT_QUEUE);
    let (input, queued) = mpsc::channel(INPUT_QUEUE);
    let (close, close_asked) = watch::channel(false);
    let (closing, closing_seen) = watch::channel(false);
    let ended = Arc::new(AtomicBool::new(false));
    tokio::spawn(write_loop(writer, queued, close_asked, closing));
    tokio::spawn(read_loop(
        reader,
        events,
        closing_seen,
        Arc::clone(&ended),
        keep,
    ));
    Spawned {
        backend: Box::new(SshBackend {
            input,
            close,
            ended,
        }),
        events: received,
    }
}

async fn write_loop(
    writer: ChannelWriteHalf<Msg>,
    mut queued: mpsc::Receiver<Input>,
    mut close: watch::Receiver<bool>,
    closing: watch::Sender<bool>,
) {
    let mut asked = close.clone();
    let give_up = async move {
        // An error is a back end that is gone, which is the same.
        let _ = asked.wait_for(|close| *close).await;
        tokio::time::sleep(CLOSE_GRACE).await;
    };
    tokio::pin!(give_up);
    loop {
        let input = tokio::select! {
            // What was queued before the end goes first.
            biased;
            input = queued.recv() => input,
            // An error is a back end that is gone, which is the same.
            _ = close.wait_for(|close| *close) => None,
        };
        let Some(input) = input else {
            break;
        };
        let sending = async {
            match input {
                Input::Bytes(bytes) => writer.data_bytes(bytes).await,
                Input::Resize(size) => {
                    writer
                        .window_change(u32::from(size.cols), u32::from(size.rows), 0, 0)
                        .await
                }
            }
        };
        let sent = tokio::select! {
            sent = sending => sent,
            () = &mut give_up => {
                tracing::debug!("the SSH terminal ends before its last input was taken");
                break;
            }
        };
        if let Err(error) = sent {
            tracing::debug!(%error, "the SSH terminal's channel takes no more input");
            break;
        }
    }
    // Asked to end, every handle dropped, or the channel failed: the end in each case. Both
    // fail harmlessly on a channel the server closed already. The reader's grace runs from here,
    // also while a connection that is stuck takes neither.
    closing.send_replace(true);
    let _ = writer.eof().await;
    let _ = writer.close().await;
}

async fn read_loop<K>(
    mut reader: ChannelReadHalf,
    events: mpsc::Sender<BackendEvent>,
    mut closing: watch::Receiver<bool>,
    ended: Arc<AtomicBool>,
    keep: K,
) {
    let mut code = None;
    let mut deadline: Option<Instant> = None;
    loop {
        let message = tokio::select! {
            message = reader.wait() => message,
            // An error is a writer that is gone, which is the same.
            _ = closing.wait_for(|closing| *closing), if deadline.is_none() => {
                deadline = Some(Instant::now() + CLOSE_GRACE);
                continue;
            }
            () = until(deadline) => {
                tracing::debug!("the SSH server did not close the terminal's channel in time");
                break;
            }
        };
        match message {
            Some(ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. }) => {
                if events
                    .send(BackendEvent::Output(data.to_vec()))
                    .await
                    .is_err()
                {
                    // The session is gone; nobody reads the rest.
                    break;
                }
            }
            Some(ChannelMsg::ExitStatus { exit_status }) => code = Some(exit_status),
            Some(ChannelMsg::Close) | None => break,
            Some(_) => {}
        }
    }
    ended.store(true, Ordering::SeqCst);
    drop(keep);
    let _ = events.send(BackendEvent::Exited(code)).await;
}

/// Sleeps until `deadline`, or forever without one.
async fn until(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
#[path = "ssh_tests.rs"]
mod tests;
