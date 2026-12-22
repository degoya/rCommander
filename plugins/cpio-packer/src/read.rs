//! Reading: the entries of an archive in its order, and the contents of one.

use std::collections::HashMap;

use crate::{
    BROKEN, CHECKSUM, HEADER, MAX_NAME, NEWC, NEWC_CRC, NOT_NEWC, TOO_MANY, TRAILER, copy, padded,
    types::{Failure, FailureKind, Sink, Source},
};

/// The memory the entries of one archive may take, of the 64 MiB a plugin has.
const INDEX_BYTES: usize = 16 * 1024 * 1024;

/// The type bits of an entry's mode.
const TYPE: u32 = 0o170_000;
const FOLDER: u32 = 0o040_000;
const FILE: u32 = 0o100_000;
const LINK: u32 = 0o120_000;

/// What an entry is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    Folder,
    /// A symbolic link; its contents are the target.
    Link,
    /// A device, a socket, a named pipe: listed, never read.
    Special,
}

/// One entry of the archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    /// The stored name without `./` before it or `/` behind it.
    pub name: String,
    pub kind: Kind,
    /// Where its contents lie, and how many bytes. A hard link without contents of its own
    /// names those of the entry that has them.
    pub data: (u64, u64),
    /// Seconds since 1970.
    pub modified: u32,
    /// Nobody may write it.
    pub readonly: bool,
    /// The entry with everything of it, from its header to the next one.
    pub stored: (u64, u64),
    /// The position of the entry whose contents this hard link shares.
    pub shares: Option<usize>,
    /// The sum its bytes must have, in the format with checksums.
    sum: Option<u32>,
}

impl Member {
    /// The folder inside the archive, empty at the top, and the last name. An absolute name keeps
    /// its `/` as the folder: what becomes of it is rCommander's to say.
    #[must_use]
    pub fn folder_and_name(&self) -> (&str, &str) {
        match self.name.rsplit_once('/') {
            Some(("", name)) => ("/", name),
            Some(split) => split,
            None => ("", &self.name),
        }
    }
}

/// An archive's entries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Index {
    pub members: Vec<Member>,
    /// The format with checksums, by the first entry.
    pub summed: bool,
    /// Where the entry that ends the archive starts, and where it ends.
    pub trailer: (u64, u64),
    /// The highest file number of an entry.
    pub last_number: u32,
}

/// The fields of a header this plugin reads.
struct Header {
    summed: bool,
    number: u32,
    mode: u32,
    links: u32,
    modified: u32,
    size: u64,
    device: (u32, u32),
    name: u64,
    sum: u32,
}

/// The field at `position` of the thirteen: eight hexadecimal digits, no sign.
fn field(header: &[u8], position: usize) -> Option<u32> {
    let digits = header.get(6 + position * 8..14 + position * 8)?;
    if !digits.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    u32::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()
}

impl Header {
    fn parse(bytes: &[u8]) -> Option<Self> {
        let summed = match bytes.get(..6)? {
            magic if magic == NEWC => false,
            magic if magic == NEWC_CRC => true,
            _ => return None,
        };
        Some(Self {
            summed,
            number: field(bytes, 0)?,
            mode: field(bytes, 1)?,
            links: field(bytes, 4)?,
            modified: field(bytes, 5)?,
            size: u64::from(field(bytes, 6)?),
            device: (field(bytes, 7)?, field(bytes, 8)?),
            name: u64::from(field(bytes, 11)?),
            sum: field(bytes, 12)?,
        })
    }

    fn kind(&self) -> Kind {
        match self.mode & TYPE {
            FOLDER => Kind::Folder,
            FILE => Kind::File,
            LINK => Kind::Link,
            _ => Kind::Special,
        }
    }
}

/// Exactly `length` bytes at `offset`; fewer is a damaged archive.
fn read_exact(src: &mut impl Source, offset: u64, length: u64) -> Result<Vec<u8>, Failure> {
    let length = u32::try_from(length).map_err(|_| Failure::bad(BROKEN))?;
    let bytes = src.read_at(offset, length)?;
    if bytes.len() == length as usize {
        Ok(bytes)
    } else {
        Err(Failure::bad(BROKEN))
    }
}

/// `name` as it is listed; empty for the archive's own root.
fn listed(name: &str) -> &str {
    let mut name = name;
    while let Some(rest) = name.strip_prefix("./") {
        name = rest;
    }
    let name = name.trim_end_matches('/');
    if name == "." { "" } else { name }
}

/// The entries of the archive behind `src`, in its order; the archive's own root (`.`) is left
/// out.
///
/// # Errors
///
/// The file is not of the newc format, a header is damaged, an entry is longer than the file,
/// the archive has no end, or it has more entries than fit into the plugin's memory.
pub fn index(src: &mut impl Source) -> Result<Index, Failure> {
    let size = src.size();
    let magic = src.read_at(0, NEWC.len() as u32)?;
    if magic != NEWC && magic != NEWC_CRC {
        return Err(Failure::bad(NOT_NEWC));
    }
    let mut index = Index {
        summed: magic == NEWC_CRC,
        ..Index::default()
    };
    // Entries of one file by its device and number: the contents, and the links without them.
    let mut holders: HashMap<(u32, u32, u32), usize> = HashMap::new();
    let mut waiting: Vec<((u32, u32, u32), usize)> = Vec::new();
    let mut memory = 0;
    let mut at = 0_u64;
    loop {
        if src.should_stop() {
            return Err(Failure::of(FailureKind::Cancelled));
        }
        let bytes = read_exact(src, at, HEADER)?;
        let header = Header::parse(&bytes).ok_or_else(|| Failure::bad(BROKEN))?;
        if header.name < 2 || header.name > MAX_NAME {
            return Err(Failure::bad(BROKEN));
        }
        let bytes = read_exact(src, at + HEADER, header.name)?;
        let name = match bytes.split_last() {
            Some((0, name)) if !name.contains(&0) => String::from_utf8_lossy(name),
            _ => return Err(Failure::bad(BROKEN)),
        };
        let data = padded(at + HEADER + header.name);
        let end = data + header.size;
        if name == TRAILER {
            index.trailer = (at, padded(end).min(size));
            break;
        }
        if end > size {
            return Err(Failure::bad(BROKEN));
        }
        let next = padded(end);
        let position = index.members.len();
        index.last_number = index.last_number.max(header.number);
        let name = listed(&name);
        if !name.is_empty() {
            memory += size_of::<Member>() + name.len();
            if memory > INDEX_BYTES {
                return Err(Failure::bad(TOO_MANY));
            }
            let kind = header.kind();
            if kind == Kind::File && header.links > 1 {
                let file = (header.device.0, header.device.1, header.number);
                if header.size > 0 {
                    holders.insert(file, position);
                } else {
                    waiting.push((file, position));
                }
            }
            index.members.push(Member {
                name: name.to_owned(),
                kind,
                data: (data, header.size),
                modified: header.modified,
                readonly: kind == Kind::File && header.mode & 0o222 == 0,
                stored: (at, next),
                shares: None,
                sum: (header.summed && kind == Kind::File).then_some(header.sum),
            });
        }
        at = next;
    }
    for (file, position) in waiting {
        if let Some(holder) = holders.get(&file).copied() {
            let (data, sum) = (index.members[holder].data, index.members[holder].sum);
            let link = &mut index.members[position];
            link.data = data;
            link.sum = sum;
            link.shares = Some(holder);
        }
    }
    Ok(index)
}

/// Writes the contents of `member` into `out`: exactly its listed size.
///
/// # Errors
///
/// The archive ends early, a stream fails, or the checksum does not match.
pub fn extract(src: &mut impl Source, member: &Member, out: &mut impl Sink) -> Result<(), Failure> {
    let sum = copy(src, member.data, out, 0, member.sum.is_some())?;
    match member.sum {
        Some(stated) if stated != sum => Err(Failure::bad(CHECKSUM)),
        _ => Ok(()),
    }
}

#[cfg(test)]
#[path = "read_tests.rs"]
mod tests;
