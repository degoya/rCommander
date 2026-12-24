//! The thread that asks AMSI, one content after the other. It opens the context with the first
//! question and a session per marked file, and closes both whenever it ends: when nobody asks any
//! more, when nobody waits for its answer, and after a failure.

use std::{
    io,
    sync::{Arc, mpsc},
    thread,
};

use tokio::sync::{OwnedSemaphorePermit, oneshot};

use super::{Context, Failure, Library};
use crate::Sample;

/// The longest name passed on, in characters.
const MAX_NAME: usize = 255;

type Answer = Result<Option<i32>, Failure>;

/// One question; without a sample only for an open context.
struct Job {
    sample: Option<Sample>,
    reply: oneshot::Sender<Answer>,
}

/// The way to the thread. Dropping it ends the thread, after the call it is in.
pub(super) struct Worker {
    jobs: mpsc::Sender<Job>,
}

impl Worker {
    /// Starts the thread, which keeps `permit` until context and session are closed.
    pub(super) fn start(
        library: Arc<dyn Library>,
        app: Arc<str>,
        permit: OwnedSemaphorePermit,
    ) -> io::Result<Self> {
        let (jobs, asked) = mpsc::channel();
        thread::Builder::new()
            .name("virus-check".to_owned())
            .spawn(move || {
                run(library.as_ref(), &app, &asked);
                drop(permit);
            })?;
        Ok(Self { jobs })
    }

    pub(super) async fn ask(&self, sample: Option<Sample>) -> Answer {
        let (reply, answer) = oneshot::channel();
        if self.jobs.send(Job { sample, reply }).is_err() {
            return Err(Failure::Ended);
        }
        answer.await.unwrap_or(Err(Failure::Ended))
    }
}

fn run(library: &dyn Library, app: &str, asked: &mpsc::Receiver<Job>) {
    let mut opened = None;
    while let Ok(Job { sample, reply }) = asked.recv() {
        // Cancelled before it began: nothing goes to the scanner.
        if reply.is_closed() {
            break;
        }
        let answer = answer(library, app, &mut opened, sample);
        let failed = answer.is_err();
        if failed {
            opened = None;
        }
        if reply.send(answer).is_err() || failed {
            break;
        }
    }
}

fn answer(
    library: &dyn Library,
    app: &str,
    opened: &mut Option<Opened>,
    sample: Option<Sample>,
) -> Answer {
    let opened = match opened {
        Some(opened) => opened,
        None => opened.insert(Opened::new(library, app)?),
    };
    sample.map(|sample| opened.scan(&sample)).transpose()
}

/// The open context and, after the first content, the session of one marked file.
struct Opened {
    context: Box<dyn Context>,
    unit: Option<u64>,
}

impl Opened {
    /// Nothing is loaded where no virus protection is registered.
    fn new(library: &dyn Library, app: &str) -> Result<Self, Failure> {
        if !library.has_provider()? {
            return Err(Failure::NoProvider);
        }
        Ok(Self {
            context: library.open(app)?,
            unit: None,
        })
    }

    fn scan(&mut self, sample: &Sample) -> Result<i32, Failure> {
        if self.unit != Some(sample.unit) {
            self.end_session();
            self.context.open_session()?;
            self.unit = Some(sample.unit);
        }
        self.context.scan(&file_name(&sample.name), &sample.bytes)
    }

    fn end_session(&mut self) {
        if self.unit.take().is_some() {
            self.context.close_session();
        }
    }
}

/// The session first; the context closes when it is dropped right after.
impl Drop for Opened {
    fn drop(&mut self) {
        self.end_session();
    }
}

/// The file's name alone, whatever the caller gave: folders and servers are nobody's business. A NUL
/// would end the name early.
fn file_name(name: &str) -> String {
    name.rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .chars()
        .take(MAX_NAME)
        .map(|c| if c == '\0' { '\u{fffd}' } else { c })
        .collect()
}
