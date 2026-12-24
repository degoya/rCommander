//! A content plugin without a component, for the tests of the lane, the cache and the sort. It
//! claims `*.val` and reads its one field, `size` with the units `px` and `cm`, from the file's
//! text: `7` is the value 7, `slow 7` the same but only in the slow pass, `none` no value,
//! `broken` a failed answer, `locked` one for a file that could not be read, `late 7` the value 7
//! after more time than the first pass has, `endless` a cancelled answer once it is stopped,
//! `text ../x` the text behind the word and `crash` a failure of the plugin itself.

use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use rc_plugin_api::content::{Answer, Field, FieldType, Value};
use rc_plugin_host::MatchSection;
use rc_plugin_types::{Failure, FailureKind};

use super::{
    ContentCatalogue, ContentFile, ContentPluginInfo, ContentReader, ContentSource, ReadError,
};
use crate::{Engine, SortKey, columns::PluginField, recover::LockOrRecover as _};

pub(crate) const ID: &str = "0193d3a0-1111-7abc-8def-0123456789ab";
/// How often a slow answer looks whether it should stop.
const TICK: Duration = Duration::from_millis(5);

/// What the test sees of the plugin.
#[derive(Default)]
pub(crate) struct Seen {
    /// Every call: the file's name and whether a slow value was allowed.
    calls: Mutex<Vec<(String, bool)>>,
    pub(crate) stopped: AtomicUsize,
    pub(crate) opened: AtomicUsize,
    pub(crate) off: AtomicBool,
}

impl Seen {
    pub(crate) fn calls(&self) -> Vec<(String, bool)> {
        self.calls.lock_or_recover("test.calls").clone()
    }
}

struct Fake {
    seen: Arc<Seen>,
    /// How long each value takes.
    pause: Duration,
}

struct Reader {
    seen: Arc<Seen>,
    pause: Duration,
}

/// `engine` with the fake as its content plugins, each value taking `pause`.
pub(crate) fn attach(engine: &Engine, pause: Duration) -> Arc<Seen> {
    let seen = Arc::new(Seen::default());
    let fake = Fake {
        seen: Arc::clone(&seen),
        pause,
    };
    assert!(engine.inner.content.source.set(Arc::new(fake)).is_ok());
    seen
}

pub(crate) fn field() -> PluginField {
    PluginField::new(ID, "size", Some("px")).expect("valid")
}

pub(crate) fn key() -> SortKey {
    SortKey::Plugin(field())
}

/// Waits until `there` holds, at most ten seconds.
pub(crate) async fn until(what: &str, mut there: impl FnMut() -> bool) {
    for _ in 0..2_000 {
        if there() {
            return;
        }
        tokio::time::sleep(TICK).await;
    }
    panic!("not in time: {what}");
}

#[async_trait]
impl ContentSource for Fake {
    async fn catalogue(&self, _engine: &Engine) -> Option<ContentCatalogue> {
        if self.seen.off.load(Ordering::Relaxed) {
            return Some(ContentCatalogue::default());
        }
        let matching = MatchSection {
            extensions: vec!["val".to_owned()],
            ..MatchSection::default()
        };
        let fields = [Field {
            name: "size".to_owned(),
            field_type: FieldType::Integer,
            units: vec!["px".to_owned(), "cm".to_owned()],
            choices: Vec::new(),
            descending: true,
        }];
        let plugin =
            ContentPluginInfo::new((ID, "Fake", "1.0.0"), matching, &fields, &BTreeMap::new())
                .with_prefix("fake");
        Some(ContentCatalogue {
            plugins: vec![plugin],
        })
    }

    async fn open(&self, _engine: &Engine, id: &str) -> Result<Box<dyn ContentReader>, ReadError> {
        assert_eq!(id, ID);
        self.seen.opened.fetch_add(1, Ordering::Relaxed);
        Ok(Box::new(Reader {
            seen: Arc::clone(&self.seen),
            pause: self.pause,
        }))
    }

    fn forget(&self) {}
}

#[async_trait]
impl ContentReader for Reader {
    async fn get(
        &mut self,
        file: &ContentFile,
        wanted: &[(u32, u32)],
        slow: bool,
        stop: &Arc<AtomicBool>,
    ) -> Result<Vec<Answer>, ReadError> {
        self.seen
            .calls
            .lock_or_recover("test.calls")
            .push((file.name.clone(), slow));
        let mut left = self.pause;
        while !left.is_zero() {
            if stop.load(Ordering::Relaxed) {
                self.seen.stopped.fetch_add(1, Ordering::Relaxed);
                return Err(ReadError::Stopped);
            }
            tokio::time::sleep(TICK).await;
            left = left.saturating_sub(TICK);
        }
        let bytes = file.window.read_uncached(0, 64).await.expect("readable");
        let text = String::from_utf8(bytes).expect("text");
        if text == "crash" {
            return Err(ReadError::Failed("plugin_crashed"));
        }
        if text.starts_with("late ") && !slow {
            return Err(ReadError::Failed("plugin_timed_out"));
        }
        if text == "endless" {
            while !stop.load(Ordering::Relaxed) {
                tokio::time::sleep(TICK).await;
            }
        }
        let answer = match text.strip_prefix("slow ") {
            Some(_) if !slow => Answer::Delayed,
            Some(number) => value(number),
            None if text.starts_with("text ") => Answer::Value(Value::Text(text[5..].to_owned())),
            None if text.starts_with("late ") => value(&text[5..]),
            None if text == "endless" => Answer::Failed(Failure::new(FailureKind::Cancelled)),
            None if text == "locked" => Answer::Failed(Failure::new(FailureKind::Io)),
            None if text == "none" => Answer::Empty,
            None if text == "broken" => Answer::Failed(Failure::new(FailureKind::BadData)),
            None => value(&text),
        };
        Ok(vec![answer; wanted.len()])
    }
}

fn value(number: &str) -> Answer {
    Answer::Value(Value::Integer(number.parse().expect("a number")))
}
