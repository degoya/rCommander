//! What a session waits for: the program's end, the end of a synchronized update.

use std::time::Instant;

use super::{SessionState, TermSession};

impl TermSession {
    /// Waits until the program has ended and its output is in the terminal; its exit code.
    pub async fn wait_exit(&self) -> Option<u32> {
        let mut state = self.shared.state.subscribe();
        match state.wait_for(|state| state.is_exited()).await {
            Ok(state) => match *state {
                SessionState::Exited { code } => code,
                SessionState::Running => None,
            },
            // The sender lives in `self`; it cannot be gone while we wait.
            Err(_) => None,
        }
    }
}

/// Sleeps until `deadline`, or forever without one.
pub(super) async fn until(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline.into()).await,
        None => std::future::pending().await,
    }
}
