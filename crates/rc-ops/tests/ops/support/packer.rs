//! A packer plugin in plain Rust (RC-120-40): what `rc-engine` puts behind
//! [`rc_vfs::PluginPackers`] over a real plugin, here with every flaw a plugin can have.
//!
//! Its format `tst`: the line `TST1`, then per entry a line `<f|d> <plain|locked> <size> <name>`
//! and the bytes. An entry named `*.link` is listed as a link, one named `*.raw` without its size.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use rc_vfs::{
    ArchiveLimits, ArchivePassword, PluginArchive, PluginChange, PluginEntry, PluginEntryKind,
    PluginEntryOut, PluginEntryOuts, PluginFormat, PluginFormatInfo, PluginPackers, PluginSlot,
    PluginSource, PluginTarget, PluginWrite, Result, Vfs, VfsError,
};
use tokio::io::AsyncReadExt as _;

use super::Harness;

const MAGIC: &str = "TST1\n";
/// The password every locked entry opens with.
pub const PASSWORD: &str = "open sesame";

/// What the plugin does wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flaw {
    /// Leaves out the last entry.
    Drops,
    /// Writes the last entry a byte short, and says so in its header.
    Shortens,
    /// Changes a byte of the first entry.
    Corrupts,
    /// Adds an entry nobody asked for.
    Adds,
    /// Fails after half of the archive.
    Fails,
    /// Crashes after half of the archive.
    Panics,
    /// Writes and writes.
    Bloats,
    /// Writes half of the archive and works on until it is stopped.
    Hangs,
    /// Says all went well when a file could not be read.
    Hides,
}

/// One entry of a `tst` archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rec {
    pub name: String,
    pub dir: bool,
    pub locked: bool,
    pub bytes: Vec<u8>,
}

impl Rec {
    pub fn file(name: &str, bytes: &[u8]) -> Self {
        Self {
            name: name.to_owned(),
            dir: false,
            locked: false,
            bytes: bytes.to_vec(),
        }
    }

    pub fn locked(name: &str, bytes: &[u8]) -> Self {
        Self {
            locked: true,
            ..Self::file(name, bytes)
        }
    }
}

/// The bytes of an archive of `recs`.
pub fn encode(recs: &[Rec]) -> Vec<u8> {
    let mut out = MAGIC.as_bytes().to_vec();
    for rec in recs {
        let kind = if rec.dir { 'd' } else { 'f' };
        let lock = if rec.locked { "locked" } else { "plain" };
        out.extend(format!("{kind} {lock} {} {}\n", rec.bytes.len(), rec.name).bytes());
        out.extend(&rec.bytes);
    }
    out
}

/// The entries of an archive; `None` when it is none.
pub fn decode(bytes: &[u8]) -> Option<Vec<Rec>> {
    let mut rest = bytes.strip_prefix(MAGIC.as_bytes())?;
    let mut recs = Vec::new();
    while !rest.is_empty() {
        let end = rest.iter().position(|byte| *byte == b'\n')?;
        let line = std::str::from_utf8(&rest[..end]).ok()?;
        rest = &rest[end + 1..];
        let mut parts = line.splitn(4, ' ');
        let (kind, lock) = (parts.next()?, parts.next()?);
        let size: usize = parts.next()?.parse().ok()?;
        recs.push(Rec {
            name: parts.next()?.to_owned(),
            dir: kind == "d",
            locked: lock == "locked",
            bytes: rest.get(..size)?.to_vec(),
        });
        rest = &rest[size..];
    }
    Some(recs)
}

/// The entries of the archive at `path` on this machine.
pub fn stored(path: &Path) -> Vec<Rec> {
    decode(&std::fs::read(path).expect("the archive")).expect("a tst archive")
}

/// The plugin and what it was asked.
pub struct Fake {
    pub info: PluginFormatInfo,
    pub flaw: Option<Flaw>,
    /// Its archives unpack only in their own order.
    pub sequential: bool,
    /// The calls that unpacked: one entry each, and the runs with their entries.
    pub singles: AtomicUsize,
    pub runs: Mutex<Vec<Vec<u64>>>,
    /// The levels it packed at.
    pub levels: Mutex<Vec<u8>>,
}

pub fn format() -> PluginFormat {
    PluginFormat::new("tst").expect("a format")
}

impl Default for Fake {
    fn default() -> Self {
        Self {
            info: PluginFormatInfo {
                format: format(),
                extension: "tst".to_owned(),
                pack: true,
                modify: true,
                delete: true,
                level: true,
            },
            flaw: None,
            sequential: false,
            singles: AtomicUsize::new(0),
            runs: Mutex::default(),
            levels: Mutex::default(),
        }
    }
}

impl Fake {
    pub fn with(flaw: Flaw) -> Self {
        Self {
            flaw: Some(flaw),
            ..Self::default()
        }
    }

    /// Installs the plugin for the jobs of `harness`.
    pub fn install(self, harness: &Harness) -> Arc<Self> {
        let fake = Arc::new(self);
        harness.queue.set_archive_plugins(fake.slot());
        fake
    }

    pub fn slot(self: &Arc<Self>) -> PluginSlot {
        PluginSlot(Some(Arc::new(Installed(Arc::clone(self)))))
    }
}

struct Installed(Arc<Fake>);

struct Opened {
    fake: Arc<Fake>,
    archive: PathBuf,
    recs: Vec<Rec>,
    password: Option<String>,
    listed: bool,
}

impl Opened {
    async fn give(&self, index: u64, out: &PluginEntryOut) -> Result<()> {
        let rec = &self.recs[usize::try_from(index).expect("index")];
        if rec.locked {
            match self.password.as_deref() {
                None => {
                    return Err(VfsError::PasswordRequired {
                        path: self.archive.clone(),
                    });
                }
                Some(PASSWORD) => {}
                Some(_) => {
                    return Err(VfsError::PasswordWrong {
                        path: self.archive.clone(),
                    });
                }
            }
        }
        out.write_at(0, &rec.bytes)
            .await
            .map_err(|error| VfsError::from_io(error, &self.archive))
    }
}

#[async_trait]
impl PluginArchive for Opened {
    async fn list(&mut self) -> Result<Vec<PluginEntry>> {
        if std::mem::replace(&mut self.listed, true) {
            return Ok(Vec::new());
        }
        Ok(self
            .recs
            .iter()
            .map(|rec| {
                let (folder, name) = rec.name.rsplit_once('/').unwrap_or(("", &rec.name));
                PluginEntry {
                    folder: folder.to_owned(),
                    name: name.to_owned(),
                    kind: if rec.dir {
                        PluginEntryKind::Dir
                    } else if rec.name.ends_with(".link") {
                        PluginEntryKind::Link
                    } else {
                        PluginEntryKind::File
                    },
                    size: (!rec.dir && !rec.name.ends_with(".raw"))
                        .then_some(rec.bytes.len() as u64),
                    packed: None,
                    modified: None,
                    readonly: false,
                    hidden: false,
                    encrypted: rec.locked,
                }
            })
            .collect())
    }

    async fn extract(&mut self, index: u64, out: PluginEntryOut) -> Result<()> {
        self.fake.singles.fetch_add(1, Ordering::SeqCst);
        self.give(index, &out).await
    }

    fn sequential(&self) -> bool {
        self.fake.sequential
    }

    async fn extract_run(
        &mut self,
        indices: &[u64],
        mut outs: Box<dyn PluginEntryOuts>,
    ) -> Result<()> {
        self.fake.runs.lock().expect("runs").push(indices.to_vec());
        for index in indices {
            let size = self.recs[usize::try_from(*index).expect("index")]
                .bytes
                .len();
            let out = outs
                .open(*index, size as u64)
                .await
                .map_err(|error| VfsError::from_io(error, &self.archive))?;
            self.give(*index, &out).await?;
            drop(out);
            outs.finish(*index).await;
        }
        Ok(())
    }
}

/// All of `source`, a piece at a time.
async fn whole(source: &dyn PluginSource) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    loop {
        let piece = source.read_at(bytes.len() as u64, 1000).await?;
        if piece.is_empty() {
            return Ok(bytes);
        }
        bytes.extend(piece);
    }
}

#[async_trait]
impl PluginPackers for Installed {
    async fn claims(&self, outer: &Arc<dyn Vfs>, archive: &Path) -> Result<Option<PluginFormat>> {
        let mut head = Vec::new();
        let stream = outer.open_read(archive).await?;
        stream
            .take(MAGIC.len() as u64)
            .read_to_end(&mut head)
            .await
            .map_err(|error| VfsError::from_io(error, archive))?;
        Ok((head == MAGIC.as_bytes()).then_some(self.0.info.format))
    }

    async fn open(
        &self,
        _format: PluginFormat,
        outer: Arc<dyn Vfs>,
        archive: &Path,
        password: Option<&ArchivePassword>,
        _limits: &ArchiveLimits,
    ) -> Result<Box<dyn PluginArchive>> {
        let mut bytes = Vec::new();
        let mut stream = outer.open_read(archive).await?;
        stream
            .read_to_end(&mut bytes)
            .await
            .map_err(|error| VfsError::from_io(error, archive))?;
        let recs = decode(&bytes).ok_or_else(|| VfsError::ArchiveDamaged {
            path: archive.to_path_buf(),
            reason: "no tst archive".to_owned(),
        })?;
        Ok(Box::new(Opened {
            fake: Arc::clone(&self.0),
            archive: archive.to_path_buf(),
            recs,
            password: password.map(|password| password.expose().to_owned()),
            listed: false,
        }))
    }

    async fn formats(&self) -> Vec<PluginFormatInfo> {
        vec![self.0.info.clone()]
    }

    async fn write(
        &self,
        _format: PluginFormat,
        archive: &Path,
        write: PluginWrite,
    ) -> Result<u64> {
        let broken = |error: std::io::Error| VfsError::from_io(error, archive);
        let mut target = write.target;
        let recs = match write.change {
            PluginChange::Pack {
                base,
                members,
                mut sources,
                level,
            } => {
                self.0.levels.lock().expect("levels").push(level);
                let mut recs = match base {
                    Some(base) => old(&*base).await.map_err(broken)?,
                    None => Vec::new(),
                };
                for (index, member) in members.into_iter().enumerate() {
                    let mut bytes = Vec::new();
                    if !member.dir {
                        let read = match sources.open(index).await {
                            Ok(source) => whole(&*source).await,
                            Err(error) => Err(error),
                        };
                        match read {
                            Ok(read) => bytes = read,
                            Err(_) if self.0.flaw == Some(Flaw::Hides) => {}
                            Err(error) => return Err(broken(error)),
                        }
                    }
                    recs.push(Rec {
                        name: member.path,
                        dir: member.dir,
                        locked: false,
                        bytes,
                    });
                }
                recs
            }
            PluginChange::Delete { base, indices } => {
                let recs = old(&*base).await.map_err(broken)?;
                let gone = |index: usize| indices.contains(&(index as u64));
                let kept = recs.into_iter().enumerate();
                kept.filter(|(index, _)| !gone(*index))
                    .map(|(_, rec)| rec)
                    .collect()
            }
        };
        let bytes = encode(&self.flawed(recs));
        let half = bytes.len() / 2;
        put(&mut *target, 0, &bytes[..half]).await.map_err(broken)?;
        match self.0.flaw {
            Some(Flaw::Fails) => {
                return Err(VfsError::ArchiveDamaged {
                    path: archive.to_path_buf(),
                    reason: "the plugin gave up".to_owned(),
                });
            }
            Some(Flaw::Panics) => panic!("the plugin crashed"),
            Some(Flaw::Hangs) => {
                while !write.cancel.load(Ordering::Relaxed) {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                return Err(VfsError::Cancelled {
                    path: archive.to_path_buf(),
                });
            }
            Some(Flaw::Bloats) => {
                // The host holds the target to its limit.
                let piece = vec![0; 256 * 1024];
                let mut at = half as u64;
                while at + piece.len() as u64 <= write.target_limit {
                    put(&mut *target, at, &piece).await.map_err(broken)?;
                    at += piece.len() as u64;
                }
                return Err(VfsError::ArchiveLimit {
                    path: archive.to_path_buf(),
                    limit: "size of the new archive",
                });
            }
            _ => {}
        }
        put(&mut *target, half as u64, &bytes[half..])
            .await
            .map_err(broken)?;
        target.sync().await.map_err(broken)?;
        Ok(bytes.len() as u64)
    }
}

impl Installed {
    fn flawed(&self, mut recs: Vec<Rec>) -> Vec<Rec> {
        match self.0.flaw {
            Some(Flaw::Drops) => {
                recs.pop();
            }
            Some(Flaw::Shortens) => {
                if let Some(rec) = recs.last_mut() {
                    rec.bytes.pop();
                }
            }
            Some(Flaw::Corrupts) => {
                if let Some(byte) = recs.first_mut().and_then(|rec| rec.bytes.first_mut()) {
                    *byte ^= 0xff;
                }
            }
            Some(Flaw::Adds) => recs.push(Rec::file("extra.txt", b"surprise")),
            _ => {}
        }
        recs
    }
}

async fn old(base: &dyn PluginSource) -> std::io::Result<Vec<Rec>> {
    let bytes = whole(base).await?;
    decode(&bytes).ok_or_else(|| std::io::Error::other("no tst archive"))
}

async fn put(target: &mut dyn PluginTarget, at: u64, bytes: &[u8]) -> std::io::Result<()> {
    let mut at = at;
    for piece in bytes.chunks(64 * 1024) {
        target.write_at(at, piece).await?;
        at += piece.len() as u64;
    }
    Ok(())
}
