//! How often the queue is read again while its jobs start and end (RC-120-88): with a few jobs on
//! every change, with many of them at most every [`EVERY`] - one reading copies every job, and a
//! batch of thousands announces several changes for each of its own.

use std::time::{Duration, Instant};

use iced::Task;

use super::QueueMsg;
use crate::app::{App, Effect, Message};

/// Up to this many jobs the queue is read on every change.
const FEW: usize = 200;
/// The least time between two readings of a longer queue.
const EVERY: Duration = Duration::from_millis(100);

/// The last reading of the queue.
#[derive(Debug, Default)]
pub struct Paced {
    /// When it was, and how many jobs it had.
    last: Option<(Instant, usize)>,
    /// A later reading is on its way.
    waiting: bool,
}

/// What a change of the queue asks for.
#[derive(Debug, PartialEq, Eq)]
enum Turn {
    Now,
    /// Once this time has passed.
    After(Duration),
    /// A reading on its way shows this change too.
    Covered,
}

impl Paced {
    /// The queue was read at `now` and had `jobs` jobs.
    pub(super) fn read(&mut self, now: Instant, jobs: usize) {
        self.last = Some((now, jobs));
    }

    fn turn(&mut self, now: Instant) -> Turn {
        if self.waiting {
            return Turn::Covered;
        }
        let Some((at, _)) = self.last.filter(|(_, jobs)| *jobs > FEW) else {
            return Turn::Now;
        };
        let left = EVERY.saturating_sub(now.saturating_duration_since(at));
        if left.is_zero() {
            return Turn::Now;
        }
        self.waiting = true;
        Turn::After(left)
    }
}

impl App {
    /// A job was queued, started, asked or ended: the queue is read again, now or soon.
    pub(in crate::app) fn queue_moved(&mut self) -> Vec<Effect> {
        match self.file_ops.paced.turn(Instant::now()) {
            Turn::Now => {
                self.refresh_queue_window();
                Vec::new()
            }
            Turn::After(left) => {
                let later = Task::perform(tokio::time::sleep(left), |()| {
                    Message::Queue(QueueMsg::Reread)
                });
                vec![Effect::Task(later)]
            }
            Turn::Covered => Vec::new(),
        }
    }

    /// The later reading is due.
    pub(super) fn queue_reread(&mut self) {
        self.file_ops.paced.waiting = false;
        self.refresh_queue_window();
    }
}

#[cfg(test)]
#[path = "paced_tests.rs"]
mod tests;
