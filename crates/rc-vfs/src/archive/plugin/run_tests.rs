//! A sequential archive read in one walk: how often the plugin is asked, and what a reader gets
//! when it leaves entries out, waits too long or meets a plugin of its own mind.

use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use tokio::io::AsyncReadExt as _;

use super::super::{
    PluginArchive, PluginEntry, PluginEntryKind, PluginEntryOut, PluginEntryOuts, PluginFormat,
    PluginPackers, PluginSlot,
};
use crate::{
    ArchiveFormat, ArchiveFs, ArchiveLimits, ArchivePassword, ArchiveSettings, LocalFs, Result,
    Vfs, VfsError,
};

/// How many entries `e0`, `e1`, ... an archive has; each holds its own name.
const ENTRIES: u64 = 5;

/// The calls that unpacked something: the indices each was asked for.
type Calls = Arc<Mutex<Vec<Vec<u64>>>>;

#[derive(Clone, Default)]
struct Fake {
    calls: Calls,
    sequential: bool,
    /// Takes a run's entries from its end.
    backwards: bool,
    /// The entry a run fails.
    broken: Option<u64>,
}

struct Opened {
    fake: Fake,
    listed: bool,
}

fn name(index: u64) -> String {
    format!("e{index}")
}

#[async_trait]
impl PluginArchive for Opened {
    async fn list(&mut self) -> Result<Vec<PluginEntry>> {
        if std::mem::replace(&mut self.listed, true) {
            return Ok(Vec::new());
        }
        Ok((0..ENTRIES)
            .map(|index| PluginEntry {
                folder: String::new(),
                name: name(index),
                kind: PluginEntryKind::File,
                size: Some(2),
                packed: None,
                modified: None,
                readonly: false,
                hidden: false,
                encrypted: false,
            })
            .collect())
    }

    async fn extract(&mut self, index: u64, out: PluginEntryOut) -> Result<()> {
        self.fake.calls.lock().expect("calls").push(vec![index]);
        out.write_at(0, name(index).as_bytes())
            .await
            .map_err(|error| VfsError::from_io(error, Path::new("entry")))
    }

    fn sequential(&self) -> bool {
        self.fake.sequential
    }

    async fn extract_run(
        &mut self,
        indices: &[u64],
        mut outs: Box<dyn PluginEntryOuts>,
    ) -> Result<()> {
        self.fake
            .calls
            .lock()
            .expect("calls")
            .push(indices.to_vec());
        let mut order = indices.to_vec();
        if self.fake.backwards {
            order.reverse();
        }
        for index in order {
            let Ok(out) = outs.open(index, 2).await else {
                continue;
            };
            let written = out.write_at(0, name(index).as_bytes()).await;
            if written.is_err() || self.fake.broken == Some(index) {
                outs.discard(index).await;
            } else {
                outs.finish(index).await;
            }
        }
        Ok(())
    }
}

#[async_trait]
impl PluginPackers for Fake {
    async fn claims(&self, _outer: &Arc<dyn Vfs>, _archive: &Path) -> Result<Option<PluginFormat>> {
        Ok(None)
    }

    async fn open(
        &self,
        _format: PluginFormat,
        _outer: Arc<dyn Vfs>,
        _archive: &Path,
        _password: Option<&ArchivePassword>,
        _limits: &ArchiveLimits,
    ) -> Result<Box<dyn PluginArchive>> {
        Ok(Box::new(Opened {
            fake: self.clone(),
            listed: false,
        }))
    }
}

/// The archive of `fake`, all of its entries expected.
fn archive(dir: &Path, fake: &Fake) -> ArchiveFs {
    let path = dir.join("a.seq");
    std::fs::write(&path, [0_u8; 64]).expect("the archive file");
    let format = ArchiveFormat::Plugin {
        format: PluginFormat::new("seq").expect("a format"),
    };
    let settings = ArchiveSettings {
        plugins: PluginSlot(Some(Arc::new(fake.clone()))),
        ..ArchiveSettings::default()
    };
    let fs = ArchiveFs::new(Arc::new(LocalFs::new()), path, format, settings);
    fs.expect_reads((0..ENTRIES).collect());
    fs
}

async fn read(fs: &ArchiveFs, index: u64) -> std::io::Result<String> {
    let path = format!("/{}", name(index));
    let mut stream = fs
        .open_read(Path::new(&path))
        .await
        .map_err(VfsError::into_io)?;
    let mut text = String::new();
    stream.read_to_string(&mut text).await?;
    Ok(text)
}

fn calls(fake: &Fake) -> Vec<Vec<u64>> {
    fake.calls.lock().expect("calls").clone()
}

fn sequential() -> Fake {
    Fake {
        sequential: true,
        ..Fake::default()
    }
}

#[tokio::test]
async fn expected_reads_of_a_sequential_archive_are_one_walk() {
    let dir = tempfile::tempdir().expect("a folder");
    let fake = sequential();
    let fs = archive(dir.path(), &fake);
    for index in 0..ENTRIES {
        assert_eq!(read(&fs, index).await.expect("read"), name(index));
    }
    assert_eq!(calls(&fake), [(0..ENTRIES).collect::<Vec<_>>()]);
}

#[tokio::test]
async fn entries_left_out_do_not_end_the_walk() {
    let dir = tempfile::tempdir().expect("a folder");
    let fake = sequential();
    let fs = archive(dir.path(), &fake);
    for index in [0, 2, 4] {
        assert_eq!(read(&fs, index).await.expect("read"), name(index));
    }
    assert_eq!(calls(&fake).len(), 1);
}

#[tokio::test]
async fn any_other_archive_is_read_entry_by_entry() {
    let dir = tempfile::tempdir().expect("a folder");
    let fake = Fake::default();
    let fs = archive(dir.path(), &fake);
    for index in 0..3 {
        assert_eq!(read(&fs, index).await.expect("read"), name(index));
    }
    assert_eq!(calls(&fake), [[0], [1], [2]]);
}

#[tokio::test]
async fn a_plugin_that_takes_another_order_loses_the_walk_and_no_entry() {
    let dir = tempfile::tempdir().expect("a folder");
    let fake = Fake {
        backwards: true,
        ..sequential()
    };
    let fs = archive(dir.path(), &fake);
    for index in 0..ENTRIES {
        assert_eq!(read(&fs, index).await.expect("read"), name(index));
    }
    let calls = calls(&fake);
    assert_eq!(calls.len(), 1 + ENTRIES as usize, "{calls:?}");
}

#[tokio::test]
async fn an_entry_that_fails_at_its_end_is_an_error_and_the_walk_goes_on() {
    let dir = tempfile::tempdir().expect("a folder");
    let fake = Fake {
        broken: Some(1),
        ..sequential()
    };
    let fs = archive(dir.path(), &fake);
    assert_eq!(read(&fs, 0).await.expect("read"), "e0");
    assert!(
        read(&fs, 1).await.is_err(),
        "all bytes came, then it failed"
    );
    assert_eq!(read(&fs, 2).await.expect("read"), "e2");
    assert_eq!(calls(&fake).len(), 1);
}

#[tokio::test]
async fn a_walk_nobody_reads_from_ends_and_the_next_read_starts_another() {
    let dir = tempfile::tempdir().expect("a folder");
    let fake = sequential();
    let fs = archive(dir.path(), &fake);
    assert_eq!(read(&fs, 0).await.expect("read"), "e0");
    tokio::time::sleep(super::PATIENCE + Duration::from_millis(500)).await;
    assert_eq!(read(&fs, 1).await.expect("read"), "e1");
    assert_eq!(read(&fs, 2).await.expect("read"), "e2");
    assert_eq!(calls(&fake), [vec![0, 1, 2, 3, 4], vec![1, 2, 3, 4]]);
}
