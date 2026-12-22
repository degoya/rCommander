//! Writing: a new archive, an archive with entries added, one without some of them. Entries that
//! stay are copied as they are stored, so what this plugin does not know of them - owners,
//! devices, the archive's own root - stays too.

use crate::{
    BROKEN, HARD_LINKS, HEADER, MAX_NAME, MORE_DATA, NAME, NEWC, NEWC_CRC, TOO_LARGE, TRAILER,
    copy, padded,
    read::{Index, index},
    types::{Failure, Sink, Source},
};

/// The size an archive is filled up to a multiple of, as `cpio` does.
const BLOCK: u64 = 512;
/// The zeros between two entries, and behind the last.
const ZEROS: [u8; BLOCK as usize] = [0; BLOCK as usize];
/// How much of what follows an archive is looked at per call.
const PROBE: u32 = 64 * 1024;

/// One file or folder to add.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct New<'a> {
    pub name: &'a str,
    pub folder: bool,
    pub size: u64,
    /// Seconds since 1970.
    pub modified: u64,
    pub readonly: bool,
}

/// An archive being written.
pub struct Writer<S: Sink> {
    out: S,
    at: u64,
    /// The format with checksums.
    summed: bool,
    /// The file number of the next entry; each new one has its own, so none is taken for a hard
    /// link of another.
    number: u32,
}

/// An entry's header and name, padded.
fn header(new: &New<'_>, number: u32, summed: bool, sum: u32) -> Result<Vec<u8>, Failure> {
    let name = new.name.trim_end_matches('/');
    // The trailer's name would end the archive there.
    let held = !name.is_empty() && !name.contains('\0') && name != TRAILER;
    if !held || name.len() as u64 >= MAX_NAME {
        return Err(Failure::bad(NAME));
    }
    let size = u32::try_from(new.size).map_err(|_| Failure::bad(TOO_LARGE))?;
    let mode = match (new.folder, new.readonly) {
        (true, _) => 0o040_755,
        (false, false) => 0o100_644,
        (false, true) => 0o100_444,
    };
    let links = if new.folder { 2 } else { 1 };
    let modified = u32::try_from(new.modified).unwrap_or(u32::MAX);
    Ok(encoded(
        summed,
        [number, mode, links, modified, size],
        name,
        sum,
    ))
}

/// The bytes of a header - owner, group and devices 0 - with `name` behind it, padded.
fn encoded(
    summed: bool,
    [number, mode, links, modified, size]: [u32; 5],
    name: &str,
    sum: u32,
) -> Vec<u8> {
    let magic = if summed { NEWC_CRC } else { NEWC };
    let mut bytes = magic.to_vec();
    let length = name.len() as u32 + 1;
    for field in [
        number, mode, 0, 0, links, modified, size, 0, 0, 0, 0, length, sum,
    ] {
        bytes.extend_from_slice(format!("{field:08x}").as_bytes());
    }
    debug_assert_eq!(bytes.len() as u64, HEADER);
    bytes.extend_from_slice(name.as_bytes());
    bytes.push(0);
    bytes.resize(padded(bytes.len() as u64) as usize, 0);
    bytes
}

impl<S: Sink> Writer<S> {
    /// A new archive.
    pub fn new(out: S) -> Self {
        Self {
            out,
            at: 0,
            summed: false,
            number: 1,
        }
    }

    /// The archive behind `base` with everything in it, to add to.
    ///
    /// # Errors
    ///
    /// The archive is damaged or something follows it, or a stream fails.
    pub fn onto(base: &mut impl Source, out: S) -> Result<Self, Failure> {
        let index = changeable(base)?;
        let mut writer = Self::of(&index, out);
        writer.keep(base, (0, index.trailer.0))?;
        Ok(writer)
    }

    fn of(index: &Index, out: S) -> Self {
        Self {
            out,
            at: 0,
            summed: index.summed,
            number: index.last_number.wrapping_add(1),
        }
    }

    /// Appends the bytes of `base` from `from` to `to` as they are.
    fn keep(&mut self, base: &mut impl Source, (from, to): (u64, u64)) -> Result<(), Failure> {
        copy(base, (from, to - from), &mut self.out, self.at, false)?;
        self.at += to - from;
        Ok(())
    }

    /// Appends the entry `new`, a file with the bytes of `contents`.
    ///
    /// # Errors
    ///
    /// The format cannot hold its name or its size, `contents` ends early, or a stream fails.
    pub fn add(
        &mut self,
        new: &New<'_>,
        contents: Option<&mut impl Source>,
    ) -> Result<(), Failure> {
        let size = if new.folder { 0 } else { new.size };
        let new = New { size, ..*new };
        // The sum stands before the contents it is of: the header is written again behind them.
        let head = header(&new, self.number, self.summed, 0)?;
        self.out.write_at(self.at, &head)?;
        let data = self.at + head.len() as u64;
        if let Some(contents) = contents.filter(|_| size > 0) {
            let sum = copy(contents, (0, size), &mut self.out, data, self.summed)?;
            if self.summed {
                let head = header(&new, self.number, true, sum)?;
                self.out.write_at(self.at, &head)?;
            }
        } else if size > 0 {
            return Err(Failure::bad(BROKEN));
        }
        self.number = self.number.wrapping_add(1);
        self.at = data + size;
        self.fill(padded(self.at))
    }

    /// Zeros up to `to`, less than a block away.
    fn fill(&mut self, to: u64) -> Result<(), Failure> {
        let zeros = &ZEROS[..(to - self.at) as usize];
        if !zeros.is_empty() {
            self.out.write_at(self.at, zeros)?;
        }
        self.at = to;
        Ok(())
    }

    /// Ends the archive.
    ///
    /// # Errors
    ///
    /// The sink fails.
    pub fn finish(mut self) -> Result<(), Failure> {
        let trailer = encoded(self.summed, [0, 0, 1, 0, 0], TRAILER, 0);
        self.out.write_at(self.at, &trailer)?;
        self.at += trailer.len() as u64;
        self.fill(self.at.next_multiple_of(BLOCK))
    }
}

/// The entries of `base`, an archive nothing but zeros follow: writing it anew loses nothing.
fn changeable(base: &mut impl Source) -> Result<Index, Failure> {
    let index = index(base)?;
    let mut at = index.trailer.1;
    while at < base.size() {
        let bytes = base.read_at(at, PROBE)?;
        if bytes.is_empty() || bytes.iter().any(|byte| *byte != 0) {
            return Err(Failure::refused(MORE_DATA));
        }
        at += bytes.len() as u64;
    }
    Ok(index)
}

/// Writes the archive behind `base` without the entries at `indices` of its listing into `out`.
///
/// # Errors
///
/// The archive is damaged or something follows it, an index names no entry, an entry to delete
/// holds the contents of a hard link that stays, or a stream fails.
pub fn delete(base: &mut impl Source, out: impl Sink, indices: &[u64]) -> Result<(), Failure> {
    let index = changeable(base)?;
    let mut gone = vec![false; index.members.len()];
    for at in indices {
        let at = usize::try_from(*at).unwrap_or(usize::MAX);
        *gone.get_mut(at).ok_or_else(|| Failure::bad(BROKEN))? = true;
    }
    let orphaned = index
        .members
        .iter()
        .zip(&gone)
        .any(|(member, goes)| !goes && member.shares.is_some_and(|holder| gone[holder]));
    if orphaned {
        return Err(Failure::refused(HARD_LINKS));
    }
    let mut writer = Writer::of(&index, out);
    let mut from = 0;
    for (member, _) in index.members.iter().zip(&gone).filter(|(_, goes)| **goes) {
        writer.keep(base, (from, member.stored.0))?;
        from = member.stored.1;
    }
    writer.keep(base, (from, index.trailer.0))?;
    writer.finish()
}

#[cfg(test)]
#[path = "write_tests.rs"]
mod tests;
