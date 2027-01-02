//! Watching the window's job queue (RC-130-110). Every command of the window - each F key, each
//! menu entry, each click - goes through one queue, and the next job waits for the one before it
//! (`subscription.rs`), so that keys pressed fast reach the engine in their order. So one command
//! that waited for a server or a network drive held every command of both panels, with the menus
//! looking well and no word of it; one that panicked held them until the next start.
//!
//! Here a job runs in a task of its own. A panic ends that job alone: it leaves its line in the
//! error log and a message in the panel. A job that takes longer than [`SLOW`] is named in the error
//! log and in the status bar, and from then on
//!
//! - the other panel's jobs run beside it, and so does the change to the other panel ([`passes`]);
//!   the jobs of its own panel wait, for they were meant for what it will show;
//! - Escape ends it when it changes nothing (`App::job_escape`). A call the system does not answer -
//!   a network drive that reconnects, a document handed to its program - goes on in its thread, and
//!   nobody waits for it. A command that writes is never ended half way.

use std::{collections::VecDeque, pin::Pin, time::Duration};

use iced::futures::future::select_all;
use rc_engine::{Command, CommandClass, Engine, PanelId};
use tokio::{
    sync::mpsc::UnboundedReceiver,
    task::{AbortHandle, JoinError, JoinHandle},
    time::{self, Instant},
};

use super::{App, Job, Message, coalesce, run_job};
use crate::{
    i18n::{error_text, t},
    recover::LogPanic as _,
};

/// How long a job runs before the log and the status bar name it and the other panel goes on.
const SLOW: Duration = Duration::from_secs(3);

type Run = fn(Engine, Job) -> Pin<Box<dyn Future<Output = Message> + Send>>;

/// The queue's end that runs the jobs.
pub struct Watch {
    engine: Engine,
    receiver: UnboundedReceiver<Job>,
    /// The window sends no more jobs.
    closed: bool,
    waiting: VecDeque<Job>,
    running: Vec<Running>,
    /// What was found out together and is still to be given to the window.
    told: VecDeque<Message>,
    /// [`SLOW`]; less in a test.
    slow: Duration,
    run: Run,
}

/// A job under way.
struct Running {
    task: JoinHandle<Message>,
    panel: PanelId,
    /// The ids of its commands.
    commands: String,
    /// It changes nothing, so Escape may end it.
    harmless: bool,
    since: Instant,
    /// The log and the status bar have named it.
    slow: bool,
}

impl Drop for Running {
    /// The window's end ends the job, as when the queue ran it itself.
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Watch {
    pub fn new(engine: Engine, receiver: UnboundedReceiver<Job>) -> Self {
        let run: Run = |engine, job| Box::pin(async move { run_job(&engine, job).await });
        Self {
            engine,
            receiver,
            closed: false,
            waiting: VecDeque::new(),
            running: Vec::new(),
            told: VecDeque::new(),
            slow: SLOW,
            run,
        }
    }

    /// What the next job comes to, or that one is slow or no longer; `None` once the queue is closed
    /// and every job has ended.
    pub async fn next(mut self) -> Option<(Message, Self)> {
        loop {
            if let Some(message) = self.told.pop_front() {
                return Some((message, self));
            }
            // The cursor steps that piled up behind a slow job are one step (RC-110-67).
            coalesce::take(&mut self.receiver, &mut self.waiting);
            while let Some(job) = self.ready() {
                self.start(job);
            }
            if self.running.is_empty() {
                // With nothing under way the first waiting job is ready, so none waits here.
                let job = self.receiver.recv().await?;
                self.waiting.push_back(job);
                continue;
            }
            let quick = self.running.iter().find(|job| !job.slow);
            let look = quick.map(|job| job.since + self.slow);
            tokio::select! {
                job = self.receiver.recv(), if !self.closed => match job {
                    Some(job) => coalesce::push(&mut self.waiting, job),
                    None => self.closed = true,
                },
                (ended, at, _) = select_all(self.running.iter_mut().map(|job| &mut job.task)) => {
                    self.ended(at, ended);
                }
                () = time::sleep_until(look.unwrap_or_else(Instant::now)), if look.is_some() => {
                    self.tell();
                }
            }
        }
    }

    /// The next job that may start: the first while nothing runs; while every job under way is slow,
    /// the first that passes them and no earlier job of its own panel.
    fn ready(&mut self) -> Option<Job> {
        if self.running.is_empty() {
            return self.waiting.pop_front();
        }
        if self.running.iter().any(|job| !job.slow) {
            return None;
        }
        let mut held: Vec<PanelId> = self.running.iter().map(|job| job.panel).collect();
        let at = self.waiting.iter().position(|job| {
            let ready = passes(job, &held);
            held.push(job.panel);
            ready
        })?;
        self.waiting.remove(at)
    }

    fn start(&mut self, job: Job) {
        let ids: Vec<&str> = job.commands.iter().map(Command::id).collect();
        let running = Running {
            panel: job.panel,
            commands: ids.join(", "),
            harmless: job.commands.iter().all(harmless),
            since: Instant::now(),
            slow: false,
            task: tokio::spawn((self.run)(self.engine.clone(), job)),
        };
        self.running.push(running);
    }

    /// Names the jobs that have become slow.
    fn tell(&mut self) {
        let waiting = self.waiting.len();
        for job in &mut self.running {
            if job.slow || job.since.elapsed() < self.slow {
                continue;
            }
            job.slow = true;
            tracing::warn!(
                commands = job.commands,
                panel = ?job.panel,
                waiting,
                seconds = self.slow.as_secs(),
                "a command has not ended; its panel's other commands wait for it"
            );
            let stop = job.harmless.then(|| job.task.abort_handle());
            self.told
                .push_back(Message::JobSlow(job.panel, Slow::Waits(stop)));
        }
    }

    /// The job at `at` came to `ended`.
    fn ended(&mut self, at: usize, ended: Result<Message, JoinError>) {
        let job = self.running.swap_remove(at);
        if job.slow {
            tracing::warn!(
                commands = job.commands,
                seconds = job.since.elapsed().as_secs(),
                stopped = ended.as_ref().is_err_and(JoinError::is_cancelled),
                "the slow command has ended"
            );
            self.told.push_back(Message::JobSlow(job.panel, Slow::Over));
        }
        let message = ended.log_panic("window.job").unwrap_or_else(|error| {
            let code = if error.is_cancelled() {
                "cancelled"
            } else {
                "command_broke"
            };
            Message::Done(job.panel, Err(code))
        });
        self.told.push_back(message);
    }
}

/// Whether `job` may run beside the slow jobs of the panels `held`: one of another panel, and the
/// change to the other panel, which a person with the keyboard in the slow one needs. Not what
/// concerns both panels.
fn passes(job: &Job, held: &[PanelId]) -> bool {
    let changes_panel = |command: &Command| matches!(command, Command::SwitchActivePanel { .. });
    if job.commands.iter().all(changes_panel) {
        return true;
    }
    !held.contains(&job.panel) && !job.commands.iter().any(of_both_panels)
}

fn of_both_panels(command: &Command) -> bool {
    let id = command.id();
    matches!(
        id,
        "panel.swap" | "panel.transfer" | "tabs.copy_to_other" | "tabs.move"
    ) || id.starts_with("workspaces.")
}

/// Whether nothing is half done when `command` is ended: it reads, or hands something to a program.
fn harmless(command: &Command) -> bool {
    rc_engine::spec(command.id())
        .is_some_and(|spec| matches!(spec.class, CommandClass::Read | CommandClass::Exec))
}

/// What the window hears of a slow job.
#[derive(Debug, Clone)]
pub enum Slow {
    /// It has not ended; with the handle that ends it, when it may be ended.
    Waits(Option<AbortHandle>),
    Over,
}

/// The slow jobs under way, by their panel.
#[derive(Debug, Default)]
pub struct SlowJobs(Vec<(PanelId, Option<AbortHandle>)>);

impl SlowJobs {
    /// What the status bar says while one is under way.
    pub fn text(&self) -> Option<&'static str> {
        let (_, stop) = self.0.first()?;
        Some(if stop.is_some() {
            t!("status.job_slow")
        } else {
            t!("status.job_slow_writes")
        })
    }
}

impl App {
    /// A job ended: its failure stands in its panel.
    pub(super) fn job_done(&mut self, panel: PanelId, ended: Result<(), &'static str>) {
        if let Err(code) = ended {
            self.pane_mut(panel).error = Some(error_text(code));
        }
    }

    pub(super) fn job_slow(&mut self, panel: PanelId, slow: Slow) {
        self.slow.0.retain(|(slow, _)| *slow != panel);
        if let Slow::Waits(stop) = slow {
            self.slow.0.push((panel, stop));
        }
    }

    /// Escape ends a slow job that may be ended, the active panel's first; whether there was one.
    pub(super) fn job_escape(&self) -> bool {
        let own = |(panel, _): &&(PanelId, _)| *panel == self.active;
        let jobs = &self.slow.0;
        let ours = jobs.iter().filter(own).chain(jobs);
        let stop = ours.filter_map(|(_, stop)| stop.as_ref()).next();
        stop.inspect(|stop| stop.abort()).is_some()
    }
}

#[cfg(test)]
#[path = "job_watch_tests.rs"]
mod tests;
