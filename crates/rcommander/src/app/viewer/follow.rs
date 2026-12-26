//! Following a file that grows, a log being written (RC-130-86): Shift+F or the switch in the
//! title row. The view runs along at the end of the file; scrolled up, or with text selected, it
//! stands still while the file goes on growing underneath.
//!
//! One look at a time: [`Request::Follow`] is a task that waits, looks ([`Follower::step`]) and
//! answers, and only its answer asks for the next one, so a slow server is never asked twice at
//! once. The task ends with its [`Following`] - switched off, another file, the viewer closed -
//! at once, in the middle of a read too. A page is asked for only once the one before came: a
//! file that grows faster than it is read costs pages, not a queue of them.
//!
//! The backend is taken from the engine before every look and never opened
//! ([`Engine::vfs_to_follow`]): a lost server is waited for until a person is back on it.
//!
//! What is followed is the file itself, in the Lister's own text. A log a viewer plugin colours is
//! a copy the plugin wrote, so its colours go until it is opened again.

use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use iced::{
    Task,
    widget::text_editor::{Action, Motion},
};
use rc_db::Db;
use rc_engine::{
    Engine, EngineError, VfsPath,
    settings::{FOLLOW_KEY, stored_bool},
    viewer::{
        self, DETECT_BYTES, Detected, Followed, Follower, Trouble, ViewMode, detect_growing, sniff,
        text,
    },
};
use rc_vfs::BackendId;
use tokio::sync::watch;

use super::{
    ViewerMessage, Viewers,
    document::DocView,
    last_page::LastPage,
    lister::{Lister, Request},
    load::{Opened, Seek},
    quick::{Quick, QuickShown},
    wrap,
};
use crate::{
    app::{App, Effect, Message},
    i18n::{self, said, t},
};

/// The pause between two looks at a file of this machine, and at one of a server.
const LOCAL_PAUSE: Duration = Duration::from_secs(1);
const SERVER_PAUSE: Duration = Duration::from_secs(2);
/// The longest pause between two tries of a server or a drive that does not answer.
const LONGEST_PAUSE: Duration = Duration::from_secs(30);

/// `viewer.follow`: whether the viewer offers to follow a file. On until the setting is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FollowAllowed(pub bool);

impl Default for FollowAllowed {
    fn default() -> Self {
        Self(true)
    }
}

/// Whether a changed setting is the one of following.
pub fn concerns(key: &str) -> bool {
    key == FOLLOW_KEY
}

/// Following in one lister: off when a file opens.
#[derive(Debug)]
pub struct Follow {
    /// The setting, as the window read it.
    pub allowed: bool,
    pub(super) on: Option<Following>,
}

impl Default for Follow {
    fn default() -> Self {
        Self {
            allowed: true,
            on: None,
        }
    }
}

impl Follow {
    pub fn is_on(&self) -> bool {
        self.on.is_some()
    }

    /// Home: the view stays where it is sent, also where the whole file fits.
    pub(super) fn stay(&mut self) {
        if let Some(following) = &mut self.on {
            following.along = false;
        }
    }
}

/// How the last look went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Live,
    /// No file at the path: a rotation is under way, or it was deleted.
    Missing,
    /// Its server or drive does not answer.
    Lost,
}

/// A file followed now.
#[derive(Debug)]
pub struct Following {
    /// Tells its answers from those of a following ended before.
    turn: u64,
    pub state: State,
    /// Looks in a row that got no answer.
    failures: u32,
    seen: Option<Seen>,
    /// The page shown reaches the end of the file it was read from.
    at_end: bool,
    /// The view runs along: the last move was not one up or to a place.
    along: bool,
    /// Dropped with this: the look under way ends.
    running: watch::Sender<()>,
}

/// The turn of the next following, of any lister: N and P give a new file the old one's id.
static NEXT_TURN: AtomicU64 = AtomicU64::new(1);

impl Following {
    fn new() -> Self {
        Self {
            turn: NEXT_TURN.fetch_add(1, Ordering::Relaxed),
            state: State::Live,
            failures: 0,
            seen: None,
            at_end: false,
            along: true,
            running: watch::Sender::new(()),
        }
    }

    /// The pause before the next look at a file on `backend`: none before the first, longer
    /// with every look that got no answer.
    fn pause(&self, backend: &BackendId) -> Duration {
        if self.seen.is_none() && self.failures == 0 && self.state == State::Live {
            return Duration::ZERO;
        }
        let pause = if *backend == BackendId::Local {
            LOCAL_PAUSE
        } else {
            SERVER_PAUSE
        };
        // Five doublings are past the longest pause already.
        (pause * (1_u32 << self.failures.min(5))).min(LONGEST_PAUSE)
    }
}

/// The file as a look found it, and what the views need to show it.
#[derive(Debug, Clone)]
pub struct Seen {
    follower: Follower,
    opened: Opened,
}

/// What a look found.
#[derive(Debug, Clone)]
pub enum News {
    Same,
    /// The file as it is now; `anew` when another one, or a shortened one, stands there.
    Moved {
        seen: Seen,
        anew: bool,
    },
    Failed(Trouble, &'static str),
}

impl Lister {
    /// Whether the file shown can be followed: text of a file on this machine or on an SFTP or
    /// FTP server, not a picture, a preview, a tree, a certificate's report or a member of an
    /// archive.
    pub fn follow_offered(&self) -> bool {
        let place = matches!(
            self.path.backend,
            BackendId::Local | BackendId::Sftp { .. } | BackendId::Ftp { .. }
        );
        // A document whose first view is the file's own text in colours; a report, a picture
        // or an office file's text is not what grows.
        let own_text = self.document.as_ref().is_none_or(|document| {
            document.views().first() == Some(&DocView::Highlighted) && !document.view().is_tree()
        });
        self.follow.allowed
            && place
            && own_text
            && self.mode != ViewMode::Image
            && self.file.as_ref().is_some_and(|file| file.image.is_none())
            && self.preview().is_none()
            && !self.preview_waiting()
    }

    /// Shift+F, or the switch: following begins with a first look, or ends.
    pub(super) fn toggle_follow(&mut self) -> Vec<Request> {
        if self.follow.on.take().is_some() || !self.follow.allowed {
            return Vec::new();
        }
        if !self.follow_offered() {
            self.note = Some(t!("viewer.follow_not_here").to_owned());
            return Vec::new();
        }
        self.follow.on = Some(Following::new());
        vec![Request::Follow]
    }

    /// Following ends where the view changed to one that shows no growing text, or the setting
    /// went off.
    pub(super) fn settle_follow(&mut self) {
        if self.follow.is_on() && !self.follow_offered() {
            self.follow.on = None;
        }
    }

    /// The answer of a look: the growth shown, a word on what is wrong, and the next look asked
    /// for. One of a following that ended is dropped.
    pub(super) fn followed(&mut self, turn: u64, news: News) -> Vec<Request> {
        self.settle_follow();
        let Some(following) = self.follow.on.as_mut().filter(|on| on.turn == turn) else {
            return Vec::new();
        };
        let mut requests = match news {
            News::Same => {
                (following.state, following.failures) = (State::Live, 0);
                self.catch_up()
            }
            News::Moved { seen, anew } => {
                (following.state, following.failures) = (State::Live, 0);
                let opened = seen.opened.clone();
                let first = following.seen.replace(seen).is_none();
                self.moved(opened, first, anew)
            }
            News::Failed(Trouble::Missing, _) => {
                (following.state, following.failures) = (State::Missing, 0);
                Vec::new()
            }
            News::Failed(Trouble::Lost, _) => {
                following.state = State::Lost;
                following.failures = following.failures.saturating_add(1);
                Vec::new()
            }
            News::Failed(Trouble::Final, code) => {
                self.follow.on = None;
                self.note = Some(t!("viewer.follow_ended", reason = i18n::error_text(code)));
                return Vec::new();
            }
        };
        requests.push(Request::Follow);
        requests
    }

    /// `opened` is the file from now on: shown at its end when following begins or another file
    /// took its place, else as far as the view runs along.
    fn moved(&mut self, opened: Opened, first: bool, anew: bool) -> Vec<Request> {
        let by_hand = self.document.is_none()
            && self
                .file
                .as_ref()
                .is_some_and(|file| file.detected != self.detected);
        self.detected = if by_hand {
            Detected::chosen(self.detected.encoding, &opened.head)
        } else {
            opened.detected
        };
        if self.note.as_deref() == Some(t!("viewer.follow_anew")) {
            self.note = None;
        }
        self.file = Some(opened);
        if !first && !anew {
            return self.catch_up();
        }
        // The colours are those of a copy the plugin wrote when the file was opened.
        self.document = None;
        self.whole = false;
        self.forget_match();
        if anew {
            self.note = Some(t!("viewer.follow_anew").to_owned());
        }
        self.show(Seek::End, None)
    }

    /// The page again when the file grew under one that reached its end: on to the new end while
    /// the view runs along. Not while a page is on its way, whose answer comes back here, nor
    /// while text is selected.
    fn catch_up(&mut self) -> Vec<Request> {
        let Some(following) = &self.follow.on else {
            return Vec::new();
        };
        let behind = following.at_end && self.end < self.size();
        if !behind || self.page_waits() || self.holds_selection() {
            return Vec::new();
        }
        let seek = if following.along {
            Seek::End
        } else {
            Seek::Stay
        };
        self.show(seek, None)
    }

    /// Whether text of the page is selected; the whole text (Ctrl+A) stays so on any page.
    fn holds_selection(&self) -> bool {
        !self.whole_selected()
            && self
                .content
                .selection()
                .is_some_and(|text| !text.is_empty())
    }

    /// Where a page is asked for while the file is followed: the same place stays the end of the
    /// file while the view runs along - other rows, a wrap, an encoding - and a move up, to a
    /// place or to a match (`marked`) ends that.
    pub(super) fn follow_seek(&mut self, seek: Seek, marked: bool) -> Seek {
        let top = self.top;
        let Some(following) = &mut self.follow.on else {
            return seek;
        };
        let along = following.along && following.at_end;
        match seek {
            Seek::Stay if along => Seek::End,
            Seek::At(at) if along && at == top && !marked => Seek::End,
            Seek::Stay => Seek::Stay,
            Seek::At(_) | Seek::Up(_) => {
                following.along = false;
                seek
            }
            Seek::Down(_) | Seek::End | Seek::Fraction(_) => {
                following.along = true;
                seek
            }
        }
    }

    /// A page arrived, `eof` when it reaches the end of the file it was read from: its last line
    /// brought into view where long lines wrap, and what the file grew by meanwhile.
    pub(super) fn follow_paged(&mut self, eof: bool) -> Vec<Request> {
        let selected = self.content.selection().is_some();
        let Some(following) = &mut self.follow.on else {
            return Vec::new();
        };
        following.at_end = eof;
        if eof && following.along && !selected {
            // The editor scrolls to its cursor.
            self.content.perform(Action::Move(Motion::DocumentEnd));
        }
        self.catch_up()
    }
}

/// `path` looked at after `pause`; `None` when `stopped`'s sender went first.
async fn look(
    (engine, db): (Engine, Option<Db>),
    path: VfsPath,
    seen: Option<Seen>,
    pause: Duration,
    mut stopped: watch::Receiver<()>,
) -> Option<News> {
    let looking = async {
        tokio::time::sleep(pause).await;
        step(&engine, db.as_ref(), &path, seen)
            .await
            .unwrap_or_else(|error| News::Failed(Trouble::of(&error), said::shown(&error)))
    };
    tokio::select! {
        biased;
        _ = stopped.changed() => None,
        news = looking => Some(news),
    }
}

async fn step(
    engine: &Engine,
    db: Option<&Db>,
    path: &VfsPath,
    seen: Option<Seen>,
) -> Result<News, EngineError> {
    let vfs = engine.vfs_to_follow(path)?;
    let Some(Seen { follower, opened }) = seen else {
        let follower = Follower::open(vfs, path.path.clone()).await?;
        let dos = viewer::is_dos_file(&path.path, &viewer::dos_extensions(db).await);
        let opened = head_of(&follower, dos).await?;
        return Ok(News::Moved {
            seen: Seen { follower, opened },
            anew: false,
        });
    };
    let short = follower.window().size() < DETECT_BYTES as u64;
    let (follower, anew) = match follower.step(vfs).await? {
        Followed::Same => return Ok(News::Same),
        Followed::Grown(next) => (next, false),
        Followed::Restarted(next) => (next, true),
    };
    let opened = if short || anew {
        // What the first bytes told - half a character, a CR whose LF had not come, nothing at
        // all in an empty file - may be told better now.
        head_of(&follower, opened.dos).await?
    } else {
        Opened {
            file: follower.window().clone(),
            last_page: LastPage::default(),
            ..opened
        }
    };
    Ok(News::Moved {
        seen: Seen { follower, opened },
        anew,
    })
}

/// The followed file as the views read it, its encoding told from its head.
async fn head_of(follower: &Follower, dos: bool) -> Result<Opened, EngineError> {
    let file = follower.window().clone();
    let head = file.read_at(0, DETECT_BYTES).await?;
    let detected = detect_growing(&head, dos);
    Ok(Opened {
        file,
        last_page: LastPage::default(),
        ending: text::detect_line_ending(&head, detected),
        image: sniff::sniff_image(&head),
        mode: sniff::suggest_mode(&head),
        head: head.iter().take(4).copied().collect(),
        detected,
        dos,
    })
}

impl Viewers {
    /// Every lister open, Quick View's included.
    fn every_lister(&mut self) -> impl Iterator<Item = &mut Lister> {
        let quick = match &mut self.quick {
            Some(Quick {
                shown: QuickShown::File(lister),
                ..
            }) => Some(&mut **lister),
            _ => None,
        };
        self.open.iter_mut().chain(quick)
    }
}

impl App {
    /// The next look at `lister`'s file, as a task.
    pub(super) fn follow_task(&self, lister: &Lister) -> Task<Message> {
        let Some(following) = &lister.follow.on else {
            return Task::none();
        };
        let (id, turn) = (lister.id, following.turn);
        let looking = look(
            (self.engine.clone(), self.db.clone()),
            lister.path.clone(),
            following.seen.clone(),
            following.pause(&lister.path.backend),
            following.running.subscribe(),
        );
        Task::future(looking).then(move |news| match news {
            Some(news) => Task::done(wrap(ViewerMessage::Follow(id, turn, news))),
            None => Task::none(),
        })
    }

    /// Reads `viewer.follow` (the start, and after it changed).
    pub(in crate::app) fn follow_allowed_task(&self) -> Task<Message> {
        let Some(db) = self.db.clone() else {
            return Task::none();
        };
        Task::perform(async move { stored_bool(&db, FOLLOW_KEY).await }, |on| {
            wrap(ViewerMessage::FollowAllowed(on))
        })
    }

    /// The setting read: off, no viewer offers it and every following ends.
    pub(super) fn on_follow_allowed(&mut self, on: bool) -> Vec<Effect> {
        self.viewers.follow = FollowAllowed(on);
        for lister in self.viewers.every_lister() {
            lister.follow.allowed = on;
            lister.settle_follow();
        }
        Vec::new()
    }
}

#[cfg(test)]
#[path = "follow_tests.rs"]
mod tests;
