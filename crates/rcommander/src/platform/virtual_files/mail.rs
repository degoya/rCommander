//! Whole mails among virtual files (RC-130-99): Outlook hands one over as a compound storage, not
//! as a file's bytes. Windows writes the storage out as a `.msg` file; this half gives the file its
//! name and is what Windows writes to: a [`Target`] with a limit, which refuses every write once the
//! person cancels. Pure and tested on every system; Windows' half is `windows/drop_target/mail.rs`.

use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use super::{
    Item,
    store::{Progress, StoreError, failed},
};
use crate::recover::LockOrRecover;

/// The most bytes of one mail, its attachments included.
pub const MAX_MAIL: u64 = 1024 * 1024 * 1024;
const EXTENSION: &str = ".msg";
/// The longest name, in bytes ([`rc_rename::check_plain`]).
const MAX_NAME: usize = 255;
/// The name of a mail whose subject leaves nothing.
const UNNAMED: &str = "mail";

/// A mail as another program holds it.
pub trait Storage {
    /// Writes the whole of it to `to`.
    fn save(&self, to: &Arc<Target>) -> Result<(), SaveError>;
}

/// Why a storage was not written. What `Target` ran into itself, it knows better.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    not(windows),
    allow(dead_code, reason = "made by the Windows drop target and the tests")
)]
pub enum SaveError {
    /// It is a storage, and no mail.
    NoMail,
    Failed,
}

/// Whether a source's `name` is a mail's.
pub fn is_named(name: &str) -> bool {
    stem(name).is_some()
}

/// `name` without the mail's extension.
fn stem(name: &str) -> Option<&str> {
    let at = name.len().checked_sub(EXTENSION.len())?;
    let (stem, extension) = (name.get(..at)?, name.get(at..)?);
    extension.eq_ignore_ascii_case(EXTENSION).then_some(stem)
}

/// The one plain file name for a mail the source calls `name`, a subject as a rule: what no name
/// may hold becomes `_`, the separators among it, and `number` goes behind it from 2 on.
pub fn file_name(name: &str, number: u32) -> String {
    let subject: String = stem(name)
        .unwrap_or(name)
        .chars()
        .map(|c| {
            // The one rule for names, asked about this character inside a name.
            let refused = rc_rename::check_plain(&format!("a{c}a")).is_some();
            if refused { '_' } else { c }
        })
        .collect();
    let end = match number {
        0 | 1 => EXTENSION.to_owned(),
        _ => format!(" ({number}){EXTENSION}"),
    };
    let mut subject = subject.trim();
    // One byte is kept for the sign before a device's name.
    let mut most = MAX_NAME - 1 - end.len();
    if subject.len() > most {
        while !subject.is_char_boundary(most) {
            most -= 1;
        }
        subject = subject[..most].trim_end();
    }
    let subject = subject.trim_end_matches(['.', ' ']);
    let subject = if subject.is_empty() { UNNAMED } else { subject };
    let named = format!("{subject}{end}");
    match rc_rename::check_plain(&named) {
        None => named,
        // "CON.msg" is the console.
        Some(_) => format!("_{named}"),
    }
}

/// The names of a transfer's mails: right in the folder, each once. Two mails with one subject are
/// two files, unlike two files with one name.
pub struct Names {
    /// The first parts of the other entries' paths, and the names given, as Windows compares.
    used: HashSet<String>,
    /// The last number given to a name.
    numbers: HashMap<String, u32>,
}

impl Names {
    pub fn beside(items: &[Item]) -> Self {
        let used = items
            .iter()
            .filter(|item| !item.mail_only)
            .filter_map(|item| item.path.iter().next())
            .map(|first| first.to_string_lossy().to_lowercase())
            .collect();
        Self {
            used,
            numbers: HashMap::new(),
        }
    }

    pub fn give(&mut self, item: &Item) -> String {
        // A subject with a separator looked like a path.
        let parts: Vec<_> = item
            .path
            .iter()
            .map(|part| part.to_string_lossy())
            .collect();
        let name = parts.join("_");
        let first = file_name(&name, 1);
        let key = first.to_lowercase();
        // A plain name that stays as it is holds its own place in `used`.
        if !item.mail_only && name.to_lowercase() == key && !self.numbers.contains_key(&key) {
            self.used.remove(&key);
        }
        let number = self.numbers.entry(key).or_default();
        loop {
            *number += 1;
            let given = file_name(&name, *number);
            if self.used.insert(given.to_lowercase()) {
                return given;
            }
        }
    }
}

/// The file a mail is written to, at any place and in any order, as a compound file is. It never
/// gets longer than its limit, and remembers the first thing that went wrong: whoever writes to it
/// passes on no more than that something did.
pub struct Target {
    path: PathBuf,
    most: u64,
    progress: Arc<Progress>,
    state: Mutex<State>,
}

struct State {
    /// `None` once closed: a holder that stays behind writes nothing any more.
    file: Option<File>,
    len: u64,
    failure: Option<StoreError>,
}

/// The write was refused or failed; [`Target::close`] says why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refused;

#[cfg_attr(
    not(windows),
    allow(dead_code, reason = "used by the Windows drop target and the tests")
)]
impl Target {
    pub fn create(path: &Path, most: u64, progress: &Arc<Progress>) -> Result<Self, StoreError> {
        let file = File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|error| failed(error, path))?;
        Ok(Self {
            path: path.to_path_buf(),
            most,
            progress: Arc::clone(progress),
            state: Mutex::new(State {
                file: Some(file),
                len: 0,
                failure: None,
            }),
        })
    }

    pub fn len(&self) -> u64 {
        self.state.lock_or_recover("mail target").len
    }

    /// Up to `count` bytes from `at` on; fewer at the end.
    pub fn read_at(&self, at: u64, count: u32) -> Result<Vec<u8>, Refused> {
        let mut bytes = Vec::new();
        self.with(at, |file, _| {
            file.seek(SeekFrom::Start(at))?;
            file.take(u64::from(count)).read_to_end(&mut bytes)?;
            Ok(())
        })?;
        Ok(bytes)
    }

    pub fn write_at(&self, at: u64, bytes: &[u8]) -> Result<(), Refused> {
        let end = at.saturating_add(bytes.len() as u64);
        self.with(end, |file, len| {
            file.seek(SeekFrom::Start(at))?;
            file.write_all(bytes)?;
            *len = end.max(*len);
            Ok(())
        })
    }

    pub fn set_len(&self, to: u64) -> Result<(), Refused> {
        self.with(to, |file, len| {
            file.set_len(to)?;
            *len = to;
            Ok(())
        })
    }

    /// Runs `work`, which reaches up to `end`, unless something went wrong before or does now.
    fn with(
        &self,
        end: u64,
        work: impl FnOnce(&mut File, &mut u64) -> io::Result<()>,
    ) -> Result<(), Refused> {
        let mut state = self.state.lock_or_recover("mail target");
        let State { file, len, failure } = &mut *state;
        let Some(file) = file.as_mut().filter(|_| failure.is_none()) else {
            return Err(Refused);
        };
        let before = *len;
        let done = if let Err(cancelled) = self.progress.go_on() {
            Err(cancelled)
        } else if end > self.most {
            let name = self.path.file_name().unwrap_or_default();
            Err(StoreError::TooLarge(name.to_string_lossy().into_owned()))
        } else {
            work(file, len).map_err(|error| failed(error, &self.path))
        };
        self.progress.read(len.saturating_sub(before));
        done.map_err(|error| {
            *failure = Some(error);
            Refused
        })
    }

    /// Closes the file; what went wrong with it, if anything did.
    pub fn close(&self) -> Result<(), StoreError> {
        let mut state = self.state.lock_or_recover("mail target");
        state.file = None;
        state.failure.take().map_or(Ok(()), Err)
    }
}

#[cfg(test)]
#[path = "mail_tests.rs"]
mod tests;
