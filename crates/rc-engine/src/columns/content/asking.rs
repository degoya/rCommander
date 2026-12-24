//! One file asked for its values: whether a plugin may see it at all, what the cache knows of it,
//! and the plugin's answers taken into the cache.
//!
//! A plugin sees plain files on this machine's drives and in WSL only - no server, no network
//! drive, no device, nothing inside an archive ([`Engine::on_this_machine`]) -, of those the ones
//! its manifest's `[match]` claims, and never a key or credential file (`docs/plugins.md`,
//! decision 8). It gets the file's name, never its folder. A file a sync client keeps in the cloud
//! is left as it is: a column does not download a folder.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use rc_plugin_api::content::{Answer, Value};
use rc_plugin_host::codes;
use rc_plugin_types::FailureKind;
use rc_vfs::{Entry, EntryKind, VfsPath};

use super::{
    ContentCatalogue, ContentFile, ContentPluginInfo, ContentReader, ReadError,
    cache::{FileKey, ValueKey},
};
use crate::{
    Engine,
    columns::PluginField,
    plugins::failure_code,
    recover::{LockOrRecover as _, LogPanic as _},
    viewer::secret,
};

/// Bytes of a file's head searched for a private key.
const KEY_HEAD_BYTES: usize = 4096;
/// The most leading bytes read to match a file against the manifests' magic.
const MAX_HEAD_BYTES: usize = 64 * 1024;

/// The files in a row a plugin may fail at as a whole before a folder gives it up: each costs a
/// new session, and one that hangs its whole time.
const MAX_FAILED_IN_A_ROW: u32 = 3;
/// The files in a row a plugin may run out of the first pass's time before the folder leaves its
/// other files to the slow pass. Below the default of `plugins.crash_limit`, whose suspension
/// would keep the slow pass from asking.
const MAX_TIMED_OUT_IN_A_ROW: u32 = 2;

/// What a file answered for one field.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Found {
    /// Its value, or that it has none.
    Known(Option<Value>),
    /// Slow: to be asked again.
    Delayed,
    /// It could not be read this time: no value now, and nothing that is known of the file.
    Unread,
}

/// The file was not asked to the end: the ask was told to stop.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Stopped;

/// The plugins as they read the files of one folder: one reader each, kept while the folder is.
pub(super) struct Asker {
    folder: VfsPath,
    catalogue: Arc<ContentCatalogue>,
    /// By plugin id; `None` for one that could not be started or was given up.
    readers: HashMap<String, Option<Box<dyn ContentReader>>>,
    /// By plugin id: the files in a row it failed at as a whole.
    failed: HashMap<String, u32>,
    /// By plugin id: the files in a row that took it longer than the first pass has.
    timed_out: HashMap<String, u32>,
    /// What could not be read: not asked again while this asker is used, never in the cache.
    unread: HashSet<ValueKey>,
    /// The fields a failure was logged for: one line per field and folder.
    warned: HashSet<PluginField>,
}

impl Asker {
    pub(super) fn new(folder: VfsPath, catalogue: Arc<ContentCatalogue>) -> Self {
        Self {
            folder,
            catalogue,
            readers: HashMap::new(),
            failed: HashMap::new(),
            timed_out: HashMap::new(),
            unread: HashSet::new(),
            warned: HashSet::new(),
        }
    }

    /// Whether it can go on for `folder` with the plugins as `catalogue` has them.
    pub(super) fn serves(&self, folder: &VfsPath, catalogue: &Arc<ContentCatalogue>) -> bool {
        self.folder == *folder && Arc::ptr_eq(&self.catalogue, catalogue)
    }

    /// What is known of `field` of `entry` without reading it: that no plugin claims it, or its
    /// value from the cache. `None`: the file has to be asked.
    pub(super) fn known(
        &self,
        engine: &Engine,
        entry: &Entry,
        field: &PluginField,
    ) -> Option<Option<Value>> {
        let Some(plugin) = self.asked(entry, field) else {
            return Some(None);
        };
        let key = self.key(entry, plugin, *field);
        let cached = engine
            .inner
            .content
            .cache
            .lock_or_recover("content.cache")
            .get(&key);
        // A plugin that is not asked again in this folder has nothing more to say.
        let given_up = matches!(self.readers.get(&plugin.id), Some(None));
        cached.or_else(|| (given_up || self.unread.contains(&key)).then_some(None))
    }

    /// The plugin to ask for `field` of `entry`; `None` when there is none.
    fn asked(&self, entry: &Entry, field: &PluginField) -> Option<&ContentPluginInfo> {
        if entry.kind != EntryKind::File {
            return None;
        }
        self.catalogue.wanted(field)?;
        self.catalogue
            .plugin(field.plugin())
            .filter(|plugin| plugin.may_claim(file_name(entry), entry.size))
    }

    fn key(&self, entry: &Entry, plugin: &ContentPluginInfo, field: PluginField) -> ValueKey {
        ValueKey {
            file: Arc::new(FileKey {
                path: self.folder.path.join(&entry.name),
                size: entry.size,
                modified: entry.modified,
            }),
            version: Arc::from(plugin.version.as_str()),
            field,
        }
    }

    /// `fields` of `entry`, one answer each in their order: from the cache, else from their
    /// plugins, each asked once for all of its fields. `slow` as [`ContentReader::get`] has it.
    pub(super) async fn ask(
        &mut self,
        engine: &Engine,
        entry: &Entry,
        fields: &[PluginField],
        slow: bool,
        stop: &Arc<AtomicBool>,
    ) -> Result<Vec<Found>, Stopped> {
        let mut found: Vec<Option<Found>> = fields
            .iter()
            .map(|field| self.known(engine, entry, field).map(Found::Known))
            .collect();
        let head_length = self
            .catalogue
            .plugins
            .iter()
            .map(|plugin| plugin.matching.head_length())
            .max()
            .unwrap_or(0)
            .clamp(KEY_HEAD_BYTES, MAX_HEAD_BYTES);
        let path = self.folder.join(&entry.name);
        let mut opened = None;
        while let Some(at) = found.iter().position(Option::is_none) {
            let id = fields[at].plugin();
            let of_plugin: Vec<usize> = (at..fields.len())
                .filter(|&other| found[other].is_none() && fields[other].plugin() == id)
                .collect();
            if opened.is_none() {
                opened = Some(open(engine, &path, entry, head_length).await);
            }
            let wanted: Vec<PluginField> = of_plugin.iter().map(|&other| fields[other]).collect();
            let answers = match opened.as_ref().and_then(Option::as_ref) {
                Some((file, head)) => {
                    self.read(engine, entry, (file, head.as_slice()), &wanted, slow, stop)
                        .await?
                }
                // Not readable, or not for a plugin.
                None => vec![Found::Known(None); wanted.len()],
            };
            for (other, answer) in of_plugin.into_iter().zip(answers) {
                found[other] = Some(answer);
            }
        }
        Ok(found
            .into_iter()
            .map(|answer| answer.unwrap_or(Found::Known(None)))
            .collect())
    }

    /// `fields`, all of one plugin, read from `file`; what it says is kept in the cache, but for
    /// a field it could not read this time.
    async fn read(
        &mut self,
        engine: &Engine,
        entry: &Entry,
        (file, head): (&ContentFile, &[u8]),
        fields: &[PluginField],
        slow: bool,
        stop: &Arc<AtomicBool>,
    ) -> Result<Vec<Found>, Stopped> {
        let catalogue = Arc::clone(&self.catalogue);
        let nothing = || vec![Found::Known(None); fields.len()];
        let Some(plugin) = fields
            .first()
            .and_then(|field| catalogue.plugin(field.plugin()))
        else {
            return Ok(nothing());
        };
        let answers = if plugin
            .matching
            .matches(&file.name, head, file.window.size())
        {
            let wanted: Vec<(u32, u32)> = fields
                .iter()
                .filter_map(|field| catalogue.wanted(field))
                .collect();
            match self
                .answers(engine, &plugin.id, file, &wanted, slow, stop)
                .await
            {
                Ok(Some(answers)) if answers.len() == fields.len() => answers,
                Ok(Some(_)) => vec![Answer::Empty; fields.len()],
                // The plugin does not start: said once, nothing kept.
                Ok(None) => return Ok(nothing()),
                Err(ReadError::Stopped) => return Err(Stopped),
                Err(ReadError::Failed(code)) => {
                    for field in fields {
                        self.warn(field, code);
                    }
                    vec![Answer::Empty; fields.len()]
                }
            }
        } else {
            vec![Answer::Empty; fields.len()]
        };
        let keep = engine.inner.content.in_force(&catalogue);
        let mut found = Vec::with_capacity(fields.len());
        for (field, answer) in fields.iter().zip(answers) {
            let value = match answer {
                Answer::Value(value) => Some(value),
                Answer::Delayed if !slow => {
                    found.push(Found::Delayed);
                    continue;
                }
                Answer::Empty | Answer::Delayed => None,
                Answer::Failed(failure) => {
                    self.warn(field, failure_code(failure.code()));
                    // The disk, or a plugin that broke off unasked: the file may answer later.
                    if matches!(failure.kind, FailureKind::Io | FailureKind::Cancelled) {
                        self.unread.insert(self.key(entry, plugin, *field));
                        found.push(Found::Unread);
                        continue;
                    }
                    None
                }
            };
            if keep {
                let key = self.key(entry, plugin, *field);
                engine
                    .inner
                    .content
                    .cache
                    .lock_or_recover("content.cache")
                    .put(key, value.clone());
            }
            found.push(Found::Known(value));
        }
        Ok(found)
    }

    /// The answers of the plugin `id`, started for the folder when it is not yet; `None` when it
    /// does not start or was given up. A reader told to stop, or that failed, is not used again:
    /// the next file has a new one, until [`MAX_FAILED_IN_A_ROW`] files failed. Whatever a reader
    /// says once `stop` is raised is no answer. Running out of time in the first pass is no
    /// failure: the values are slow.
    async fn answers(
        &mut self,
        engine: &Engine,
        id: &str,
        file: &ContentFile,
        wanted: &[(u32, u32)],
        slow: bool,
        stop: &Arc<AtomicBool>,
    ) -> Result<Option<Vec<Answer>>, ReadError> {
        let delayed = || Ok(Some(vec![Answer::Delayed; wanted.len()]));
        if !slow
            && self
                .timed_out
                .get(id)
                .is_some_and(|files| *files >= MAX_TIMED_OUT_IN_A_ROW)
        {
            return delayed();
        }
        if !self.readers.contains_key(id) {
            let started = match engine.inner.content.source().open(engine, id).await {
                Ok(reader) => Some(reader),
                Err(ReadError::Stopped) => return Err(ReadError::Stopped),
                Err(ReadError::Failed(code)) => {
                    tracing::warn!(plugin = %id, code, "a content plugin did not start; its columns stay empty");
                    None
                }
            };
            self.readers.insert(id.to_owned(), started);
        }
        if stop.load(Ordering::Relaxed) {
            return Err(ReadError::Stopped);
        }
        let Some(Some(reader)) = self.readers.get_mut(id) else {
            return Ok(None);
        };
        let answers = reader.get(file, wanted, slow, stop).await;
        let stopped = stop.load(Ordering::Relaxed);
        match &answers {
            Ok(_) => {
                self.failed.remove(id);
                if !slow {
                    self.timed_out.remove(id);
                }
            }
            Err(ReadError::Failed(_)) if stopped => {
                self.readers.remove(id);
            }
            Err(ReadError::Failed(codes::PLUGIN_TIMED_OUT)) if !slow => {
                self.readers.remove(id);
                *self.timed_out.entry(id.to_owned()).or_default() += 1;
                return delayed();
            }
            Err(ReadError::Stopped) => {
                self.readers.remove(id);
            }
            Err(ReadError::Failed(code)) => {
                self.readers.remove(id);
                let failed = self.failed.entry(id.to_owned()).or_default();
                *failed += 1;
                if *failed >= MAX_FAILED_IN_A_ROW {
                    tracing::warn!(plugin = %id, code, "a content plugin keeps failing; this folder does not ask it again");
                    self.readers.insert(id.to_owned(), None);
                }
            }
        }
        if stopped {
            return Err(ReadError::Stopped);
        }
        answers.map(Some)
    }

    /// One line per field and folder; no name of a file in it.
    fn warn(&mut self, field: &PluginField, code: &str) {
        if self.warned.insert(*field) {
            tracing::warn!(
                plugin = %field.plugin(),
                field = %field.field(),
                code,
                "a content plugin did not read a file; its field stays empty"
            );
        }
    }
}

/// `entry` at `path` opened, with its first `head_length` bytes; `None` when it cannot be read or
/// no plugin may see it. A function of its own: a reader is no part of what waits here.
async fn open(
    engine: &Engine,
    path: &VfsPath,
    entry: &Entry,
    head_length: usize,
) -> Option<(ContentFile, Vec<u8>)> {
    if engine.refused(path).await {
        return None;
    }
    let real = path.path.clone();
    let elsewhere = tokio::task::spawn_blocking(move || rc_vfs::only_in_cloud(&real))
        .await
        .log_panic("engine.content_cloud_check");
    if elsewhere.unwrap_or(true) {
        return None;
    }
    let window = engine.open_for_view(path).await.ok()?;
    let head = window.read_uncached(0, head_length).await.ok()?;
    if secret::has_private_key(&head[..head.len().min(KEY_HEAD_BYTES)]) {
        return None;
    }
    let file = ContentFile {
        window: Arc::new(window),
        name: file_name(entry).to_owned(),
    };
    Some((file, head))
}

/// The name a plugin sees: the last part - in a flat view an entry's name carries its folders.
fn file_name(entry: &Entry) -> &str {
    let start = entry
        .name
        .rfind(std::path::is_separator)
        .map_or(0, |separator| separator + 1);
    &entry.name[start..]
}
