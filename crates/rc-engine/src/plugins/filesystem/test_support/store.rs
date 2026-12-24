//! One store of the tree in memory: each call noted, asked about and failed as the test wants it.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use async_trait::async_trait;
use rc_plugin_api::filesystem::{Entry, EntryKind, Listing, Prompt, WriteMode, version_changed};
use rc_plugin_host::{Asker, SinkWriter, SourceReader};
use rc_plugin_types::{Failure, FailureKind};

use super::{super::store::Store, FakeTree, entry};

pub(super) struct FakeStore {
    pub(super) tree: Arc<FakeTree>,
    pub(super) cancel: Arc<AtomicBool>,
    pub(super) closed: bool,
    /// The file whose parts are still at the server.
    pub(super) leftover: Option<String>,
}

fn missing() -> Failure {
    Failure::new(FailureKind::NotFound)
}

fn parent(path: &str) -> &str {
    match path.rsplit_once('/') {
        Some(("", _)) | None => "/",
        Some((parent, _)) => parent,
    }
}

impl FakeStore {
    /// Takes the parts of `path` back that it sent; one that fails is tried with the next look.
    async fn take_back(&mut self, path: &str) {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let fails = self.tree.aborts.load(Ordering::SeqCst) > 0;
        if fails {
            self.tree.aborts.fetch_sub(1, Ordering::SeqCst);
            self.leftover = Some(path.to_owned());
        }
        let call = if fails { "abort failed" } else { "abort" };
        self.tree.state().calls.push(format!("{call} {path}"));
    }

    async fn begin(
        &mut self,
        asker: &Arc<dyn Asker>,
        call: &str,
        path: &str,
    ) -> Result<(), Failure> {
        let failure = {
            let mut state = self.tree.state();
            let line = format!("{call} {path}");
            while state
                .meanwhile
                .front()
                .is_some_and(|(starts, ..)| line.starts_with(starts.as_str()))
                && let Some((_, path, bytes)) = state.meanwhile.pop_front()
            {
                if !self.tree.versions.load(Ordering::SeqCst) {
                    let time = "2026-02-03T04:05:06+00:00".to_owned();
                    state.modified.insert(path.clone(), time);
                }
                state.put(&path, bytes);
            }
            let mut failure = state.fail.take();
            let next = state.failing.front();
            if next.is_some_and(|(starts, _)| line.starts_with(starts.as_str())) {
                failure = state.failing.pop_front().map(|(_, failure)| failure);
            }
            state.calls.push(line);
            failure
        };
        if self.tree.silent.load(Ordering::SeqCst) {
            std::future::pending::<()>().await;
        }
        if self.tree.asks.load(Ordering::SeqCst) {
            let question = Prompt {
                code: "mem.go_on".to_owned(),
                params: Vec::new(),
            };
            if asker.confirm(question).await {
                self.tree.answered.fetch_add(1, Ordering::SeqCst);
            }
        }
        if self.tree.trap.swap(false, Ordering::SeqCst) {
            self.closed = true;
            return Err(Failure::coded(FailureKind::Other, "plugin_crashed"));
        }
        failure.map_or(Ok(()), Err)
    }
}

impl FakeStore {
    /// Whether the file at `path` is `version`.
    fn holds(&self, path: &str, version: &str) -> Result<(), Failure> {
        match self.tree.version(path) {
            None => Err(missing()),
            Some(now) if now == version => Ok(()),
            Some(_) => Err(version_changed()),
        }
    }

    /// The bytes from `offset` into `out`, and how many.
    async fn hand_out(
        &self,
        path: &str,
        (offset, length): (u64, u64),
        mut out: Box<dyn SinkWriter>,
    ) -> Result<u64, Failure> {
        let bytes = self.tree.bytes(path).ok_or_else(missing)?;
        let from = usize::try_from(offset).expect("small").min(bytes.len());
        let to = bytes
            .len()
            .min(from + usize::try_from(length).expect("small"));
        let to = match self.tree.cut_short.swap(false, Ordering::SeqCst) {
            true => from + (to - from) / 2,
            false => to,
        };
        let mut done = 0;
        for piece in bytes[from..to].chunks(100_000) {
            out.write_at(done, piece)
                .await
                .map_err(|_| Failure::coded(FailureKind::Io, "plugin_sink_failed"))?;
            done += piece.len() as u64;
        }
        Ok(done)
    }
}

#[async_trait]
impl Store for FakeStore {
    fn is_closed(&self) -> bool {
        self.closed
    }

    async fn list(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        _cursor: Option<&str>,
    ) -> Result<Listing, Failure> {
        self.begin(asker, "list", path).await?;
        let mut state = self.tree.state();
        if let Some(batch) = state.scripted.pop_front() {
            return Ok(batch);
        }
        if path != "/" && !matches!(state.nodes.get(path), Some(None)) {
            return Err(missing());
        }
        let entries = state
            .nodes
            .iter()
            .filter(|(at, _)| parent(at) == path)
            .map(|(at, node)| listed(at, node.as_deref()))
            .collect();
        Ok(Listing {
            entries,
            next: None,
        })
    }

    async fn stat(&mut self, asker: &Arc<dyn Asker>, path: &str) -> Result<Entry, Failure> {
        self.begin(asker, "stat", path).await?;
        if let Some(left) = self.leftover.take() {
            self.take_back(&left).await;
        }
        if path == "/" {
            return Ok(entry("", EntryKind::Folder));
        }
        let state = self.tree.state();
        let node = state.nodes.get(path).ok_or_else(missing)?;
        Ok(Entry {
            attributes: state.attributes.get(path).copied().unwrap_or(0),
            modified: state.modified.get(path).cloned(),
            ..listed(path, node.as_deref())
        })
    }

    async fn read(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        offset: u64,
        length: u64,
        out: Box<dyn SinkWriter>,
    ) -> Result<u64, Failure> {
        self.begin(asker, "read", &format!("{path} {offset}+{length}"))
            .await?;
        while self.tree.hangs.load(Ordering::SeqCst) {
            if self.cancel.load(Ordering::SeqCst) {
                self.closed = true;
                return Err(Failure::coded(FailureKind::Cancelled, "plugin_cancelled"));
            }
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
        self.hand_out(path, (offset, length), out).await
    }

    async fn write(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        mode: WriteMode,
        src: Arc<dyn SourceReader>,
    ) -> Result<(), Failure> {
        self.begin(
            asker,
            "write",
            &format!("{path} {mode:?} {}", src.info().size),
        )
        .await?;
        if mode == WriteMode::CreateNew && self.tree.has(path) {
            return Err(Failure::new(FailureKind::Exists));
        }
        let mut bytes = match mode {
            WriteMode::Append => self.tree.bytes(path).unwrap_or_default(),
            WriteMode::CreateNew | WriteMode::Truncate => Vec::new(),
        };
        if self.tree.in_flight.load(Ordering::SeqCst) {
            while !self.cancel.load(Ordering::SeqCst) {
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
            self.take_back(path).await;
            return Err(Failure::coded(FailureKind::Cancelled, "plugin_cancelled"));
        }
        let mut offset = 0;
        while offset < src.info().size {
            if self.tree.hangs.load(Ordering::SeqCst) {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            let Ok(piece) = src.read_at(offset, 70_000).await else {
                self.take_back(path).await;
                return Err(Failure::coded(FailureKind::Io, "plugin_source_failed"));
            };
            if piece.is_empty() {
                break;
            }
            offset += piece.len() as u64;
            bytes.extend(piece);
        }
        self.tree.file(path, &bytes);
        Ok(())
    }

    async fn rename(
        &mut self,
        asker: &Arc<dyn Asker>,
        old: &str,
        new: &str,
        replace: bool,
    ) -> Result<(), Failure> {
        self.begin(asker, "rename", &format!("{old} {new} {replace}"))
            .await?;
        let mut state = self.tree.state();
        if !replace && state.nodes.contains_key(new) {
            return Err(Failure::new(FailureKind::Exists));
        }
        let below = format!("{old}/");
        let moved: Vec<String> = state
            .nodes
            .keys()
            .filter(|at| *at == old || at.starts_with(&below))
            .cloned()
            .collect();
        if moved.is_empty() {
            return Err(missing());
        }
        for from in moved {
            let node = state.nodes.remove(&from).flatten();
            let to = format!("{new}{}", &from[old.len()..]);
            *state.written.entry(to.clone()).or_default() += 1;
            state.nodes.insert(to, node);
        }
        Ok(())
    }

    async fn mkdir(&mut self, asker: &Arc<dyn Asker>, path: &str) -> Result<(), Failure> {
        self.begin(asker, "mkdir", path).await?;
        if self.tree.has(path) {
            return Err(Failure::new(FailureKind::Exists));
        }
        self.tree.dir(path);
        Ok(())
    }

    async fn remove_file(&mut self, asker: &Arc<dyn Asker>, path: &str) -> Result<(), Failure> {
        self.begin(asker, "remove_file", path).await?;
        let gone = self.tree.state().nodes.remove(path);
        gone.map(|_| ()).ok_or_else(missing)
    }

    async fn remove_dir(&mut self, asker: &Arc<dyn Asker>, path: &str) -> Result<(), Failure> {
        self.begin(asker, "remove_dir", path).await?;
        let mut state = self.tree.state();
        if state.nodes.keys().any(|at| parent(at) == path) {
            return Err(Failure::coded(FailureKind::Other, "mem.not_empty"));
        }
        state.nodes.remove(path).map(|_| ()).ok_or_else(missing)
    }

    async fn set_mtime(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        modified: &str,
    ) -> Result<(), Failure> {
        self.begin(asker, "set_mtime", &format!("{path} {modified}"))
            .await
    }

    async fn set_attributes(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        attributes: u32,
    ) -> Result<(), Failure> {
        self.begin(asker, "set_attributes", path).await?;
        self.tree
            .state()
            .attributes
            .insert(path.to_owned(), attributes);
        Ok(())
    }

    async fn free_space(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
    ) -> Result<Option<u64>, Failure> {
        self.begin(asker, "free_space", path).await?;
        Ok(Some(1 << 30))
    }

    async fn stat_version(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
    ) -> Result<Option<String>, Failure> {
        // As the host has it for a plugin of an earlier contract, which is not called.
        if !self.tree.versions.load(Ordering::SeqCst) {
            return Ok(None);
        }
        self.begin(asker, "stat_version", path).await?;
        let version = self.tree.version(path).ok_or_else(missing)?;
        Ok((!self.tree.weak.load(Ordering::SeqCst)).then_some(version))
    }

    async fn read_version(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        version: &str,
        (offset, length): (u64, u64),
        out: Box<dyn SinkWriter>,
    ) -> Result<u64, Failure> {
        let what = format!("{path} {offset}+{length}");
        self.begin(asker, "read_version", &what).await?;
        self.holds(path, version)?;
        self.hand_out(path, (offset, length), out).await
    }

    async fn write_version(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        version: &str,
        src: Arc<dyn SourceReader>,
    ) -> Result<(), Failure> {
        let what = format!("{path} {}", src.info().size);
        self.begin(asker, "write_version", &what).await?;
        self.holds(path, version)?;
        self.write(asker, path, WriteMode::Truncate, src).await
    }

    async fn rename_version(
        &mut self,
        asker: &Arc<dyn Asker>,
        old: &str,
        new: &str,
        version: &str,
    ) -> Result<(), Failure> {
        let what = format!("{old} {new}");
        self.begin(asker, "rename_version", &what).await?;
        self.holds(new, version)?;
        self.rename(asker, old, new, true).await
    }

    async fn remove_version(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        version: &str,
    ) -> Result<(), Failure> {
        self.begin(asker, "remove_version", path).await?;
        self.holds(path, version)?;
        self.tree.state().nodes.remove(path);
        Ok(())
    }
}

fn listed(path: &str, node: Option<&[u8]>) -> Entry {
    let name = path.rsplit('/').next().unwrap_or_default();
    match node {
        None => entry(name, EntryKind::Folder),
        Some(bytes) => Entry {
            size: Some(bytes.len() as u64),
            ..entry(name, EntryKind::File)
        },
    }
}
