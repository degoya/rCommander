//! Archives written byte by byte, and streams in memory.

use crate::types::{Failure, FailureKind, Sink, Source};

/// A file in memory; `stopped`: the person moved on.
#[derive(Clone, Default)]
pub struct Bytes {
    pub bytes: Vec<u8>,
    pub stopped: bool,
}

impl Bytes {
    pub fn of(bytes: &[u8]) -> Self {
        Self {
            bytes: bytes.to_vec(),
            stopped: false,
        }
    }
}

impl Source for Bytes {
    fn size(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn read_at(&mut self, offset: u64, length: u32) -> Result<Vec<u8>, Failure> {
        let start = usize::try_from(offset)
            .unwrap_or(usize::MAX)
            .min(self.bytes.len());
        let end = start.saturating_add(length as usize).min(self.bytes.len());
        Ok(self.bytes[start..end].to_vec())
    }

    fn should_stop(&mut self) -> bool {
        self.stopped
    }
}

/// A sink in memory, which can be full.
#[derive(Default)]
pub struct Written {
    pub bytes: Vec<u8>,
    pub limit: Option<usize>,
}

impl Sink for &mut Written {
    fn write_at(&mut self, offset: u64, bytes: &[u8]) -> Result<(), Failure> {
        let start = offset as usize;
        let end = start + bytes.len();
        if self.limit.is_some_and(|limit| end > limit) {
            return Err(Failure::of(FailureKind::Io));
        }
        assert!(start <= self.bytes.len(), "a hole in the output");
        if end > self.bytes.len() {
            self.bytes.resize(end, 0);
        }
        self.bytes[start..end].copy_from_slice(bytes);
        Ok(())
    }
}

/// One entry as the tests write it: the header's fields that matter, spelled out here and not
/// taken from the plugin's own writer.
#[derive(Clone)]
pub struct Raw<'a> {
    pub magic: &'a str,
    pub number: u32,
    pub mode: u32,
    pub links: u32,
    pub modified: u32,
    pub name: &'a str,
    pub data: &'a [u8],
    pub sum: u32,
}

impl<'a> Raw<'a> {
    pub fn file(name: &'a str, data: &'a [u8]) -> Self {
        Self {
            magic: "070701",
            number: 7,
            mode: 0o100_644,
            links: 1,
            modified: 1_763_546_400,
            name,
            data,
            sum: 0,
        }
    }

    pub fn folder(name: &'a str) -> Self {
        Self {
            mode: 0o040_755,
            links: 2,
            ..Self::file(name, b"")
        }
    }

    pub fn trailer() -> Self {
        Self {
            number: 0,
            mode: 0,
            modified: 0,
            ..Self::file("TRAILER!!!", b"")
        }
    }

    pub fn bytes(&self) -> Vec<u8> {
        let mut out = format!(
            "{}{:08X}{:08X}{:08X}{:08X}{:08X}{:08X}{:08X}{:08X}{:08X}{:08X}{:08X}{:08X}{:08X}{}\0",
            self.magic,
            self.number,
            self.mode,
            1000,
            1000,
            self.links,
            self.modified,
            self.data.len(),
            8,
            1,
            0,
            0,
            self.name.len() + 1,
            self.sum,
            self.name
        )
        .into_bytes();
        out.resize(out.len().next_multiple_of(4), 0);
        out.extend_from_slice(self.data);
        out.resize(out.len().next_multiple_of(4), 0);
        out
    }
}

/// An archive of `entries` with its trailer, filled up to 512 bytes as `cpio` does.
pub fn archive(entries: &[Raw<'_>]) -> Vec<u8> {
    let mut out: Vec<u8> = entries.iter().flat_map(Raw::bytes).collect();
    out.extend(Raw::trailer().bytes());
    out.resize(out.len().next_multiple_of(512), 0);
    out
}
