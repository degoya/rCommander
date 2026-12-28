//! Virtual files (RC-130-97): files another program hands over without a path, because they lie in
//! no folder yet - out of a ZIP the Explorer shows, a mail's attachments. The source lists them as
//! a `FILEGROUPDESCRIPTORW` ("FileGroupDescriptorW") and hands out each one's bytes on request
//! ("FileContents"). [`decode`] reads the list, `store.rs` writes the files into a folder of ours,
//! `mail.rs` a whole mail among them; all are pure and tested on every system. Windows' half is
//! `windows/drop_target.rs`.
//!
//! Names, sizes and the count are another program's words. A name is taken only when every part of
//! it is a plain name Windows can hold ([`rc_rename::check_plain`]): no `..`, no drive, no leading
//! separator, no data stream, no device. A size is only ever a limit and a check for what is read.

use std::{
    collections::HashMap,
    fmt,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};

use iced::Task;

pub mod mail;
pub mod store;

/// The most entries of one list; a longer one is refused whole, never taken in part.
pub const MAX_ITEMS: usize = 100_000;

/// `sizeof(FILEDESCRIPTORW)`, and where its fields lie.
const DESCRIPTOR_LEN: usize = 592;
const ATTRIBUTES_AT: usize = 36;
const WRITTEN_AT: usize = 56;
const SIZE_HIGH_AT: usize = 64;
const SIZE_LOW_AT: usize = 68;
const NAME_AT: usize = 72;
/// `FD_ATTRIBUTES`, `FD_WRITESTIME`, `FD_FILESIZE`: which fields the source filled in.
const HAS_ATTRIBUTES: u32 = 0x4;
const HAS_WRITTEN: u32 = 0x20;
const HAS_SIZE: u32 = 0x40;
/// `FILE_ATTRIBUTE_DIRECTORY`.
const DIRECTORY: u32 = 0x10;

/// One entry of a list whose name was taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// Its place in the source's list, by which its bytes are asked for.
    pub index: usize,
    /// Its path below the folder it goes to: plain names only.
    pub path: PathBuf,
    pub folder: bool,
    /// The size the source states.
    pub size: Option<u64>,
    pub modified: Option<SystemTime>,
    /// The name cannot stand as it is, and is a mail's: taken only when the source hands over a
    /// whole mail, whose name is a subject and may be changed (`mail.rs`). `path` is a plain name.
    pub mail_only: bool,
}

/// What a source lists.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listing {
    pub items: Vec<Item>,
    /// How many entries were left out for their name.
    pub refused: usize,
}

/// Why a list was not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    not(windows),
    allow(dead_code, reason = "made by the Windows drop target and the tests")
)]
pub enum ListError {
    /// It is not there or no complete list.
    Unreadable,
    /// It has more than [`MAX_ITEMS`] entries.
    TooMany,
}

/// The entries of a `FILEGROUPDESCRIPTORW` block. Global memory is rounded up, so bytes behind the
/// last entry are nothing; a block shorter than its own count says is no list.
#[cfg_attr(
    not(windows),
    allow(dead_code, reason = "made by the Windows drop target and the tests")
)]
pub fn decode(bytes: &[u8]) -> Result<Listing, ListError> {
    let count = word(bytes, 0).ok_or(ListError::Unreadable)? as usize;
    if count > MAX_ITEMS {
        return Err(ListError::TooMany);
    }
    let entries = bytes[4..]
        .get(..count * DESCRIPTOR_LEN)
        .ok_or(ListError::Unreadable)?;
    let mut listing = Listing::default();
    let mut names = Names::default();
    for (index, entry) in entries.as_chunks::<DESCRIPTOR_LEN>().0.iter().enumerate() {
        match item(index, entry, &mut names) {
            Some(item) => listing.items.push(item),
            None => listing.refused += 1,
        }
    }
    Ok(listing)
}

/// The entry `bytes` describe; `None` when its name is not taken.
fn item(index: usize, bytes: &[u8], names: &mut Names) -> Option<Item> {
    let flags = word(bytes, 0)?;
    let has = |flag: u32| flags & flag != 0;
    let folder = has(HAS_ATTRIBUTES) && word(bytes, ATTRIBUTES_AT)? & DIRECTORY != 0;
    let units: Vec<u16> = bytes[NAME_AT..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .take_while(|&unit| unit != 0)
        .collect();
    let wide = |high: usize, low: usize| {
        Some(u64::from(word(bytes, high)?) << 32 | u64::from(word(bytes, low)?))
    };
    let plain = String::from_utf16(&units)
        .ok()
        .and_then(|name| relative(&name, folder))
        .filter(|path| names.take(path, folder));
    let mail_only = plain.is_none();
    let path = match plain {
        Some(path) => path,
        None => {
            let name = String::from_utf16_lossy(&units);
            if folder || !mail::is_named(&name) {
                return None;
            }
            PathBuf::from(mail::file_name(&name, 1))
        }
    };
    Some(Item {
        index,
        path,
        folder,
        size: if has(HAS_SIZE) && !folder {
            wide(SIZE_HIGH_AT, SIZE_LOW_AT)
        } else {
            None
        },
        modified: if has(HAS_WRITTEN) {
            wide(WRITTEN_AT + 4, WRITTEN_AT).and_then(rc_vfs::file_time)
        } else {
            None
        },
        mail_only,
    })
}

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    let field = bytes.get(at..at + 4)?;
    Some(u32::from_le_bytes([field[0], field[1], field[2], field[3]]))
}

/// `name` as a path below a folder, `None` unless each part is a plain name. A folder's name may
/// end in one separator.
fn relative(name: &str, folder: bool) -> Option<PathBuf> {
    let name = if folder {
        name.strip_suffix(['\\', '/']).unwrap_or(name)
    } else {
        name
    };
    let mut path = PathBuf::new();
    for part in name.split(['\\', '/']) {
        // An empty part - a leading or a doubled separator - is no plain name either.
        if rc_rename::check_plain(part).is_some() {
            return None;
        }
        path.push(part);
    }
    Some(path)
}

/// The names taken so far, as Windows tells names apart: in any case.
#[derive(Default)]
struct Names(HashMap<String, bool>);

impl Names {
    /// Whether `path` can stand beside the ones before: a file once, and nothing below a file. A
    /// folder named again, or first named by what lies in it, is the same folder.
    fn take(&mut self, path: &Path, folder: bool) -> bool {
        let key = |path: &Path| path.to_string_lossy().to_lowercase();
        let above: Vec<String> = path
            .ancestors()
            .skip(1)
            .filter(|above| !above.as_os_str().is_empty())
            .map(key)
            .collect();
        if above.iter().any(|above| self.0.get(above) == Some(&false)) {
            return false;
        }
        match self.0.get(&key(path)) {
            Some(&known) if !(known && folder) => return false,
            _ => {}
        }
        self.0.extend(above.into_iter().map(|above| (above, true)));
        self.0.insert(key(path), folder);
        true
    }
}

/// What a source hands out for an entry.
#[cfg_attr(
    not(windows),
    allow(dead_code, reason = "made by the Windows drop target and the tests")
)]
pub enum Handout<'a> {
    File(Contents<'a>),
    /// A compound storage: a whole mail.
    Storage(Box<dyn mail::Storage + 'a>),
}

/// The bytes of one file, and what the source's side says about their end.
pub struct Contents<'a> {
    pub reader: Box<dyn Read + 'a>,
    pub extent: Extent,
}

/// How many bytes a source has for a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    not(windows),
    allow(dead_code, reason = "made by the Windows drop target and the tests")
)]
pub enum Extent {
    /// A block of memory of this size, rounded up: the list's size says where the file ends.
    Block(u64),
    /// A stream that ends by itself; the size it states of its own, if any.
    Stream(Option<u64>),
}

/// Why a file's bytes were not handed out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    not(windows),
    allow(dead_code, reason = "made by the Windows drop target and the tests")
)]
pub enum OpenError {
    /// The source has the entry only in a form that is no file's bytes.
    OtherForm,
    /// It has them and failed.
    Failed,
}

/// A source, open on the thread that reads it.
pub trait Source {
    fn listing(&self) -> Result<Listing, ListError>;
    fn open(&self, item: &Item) -> Result<Handout<'_>, OpenError>;
    /// The zone the source says its files come from (`URLZONE`); `None` when it says nothing.
    fn zone(&self) -> Option<u32>;
    /// The files were taken, or not: the source may let go of them.
    fn finish(&self, taken: bool);
}

/// What another program offers: opened on the thread that reads it, which may take its time.
pub trait Offer: Send + Sync {
    fn open(&self) -> Option<Box<dyn Source>>;
}

/// An [`Offer`] a message can carry.
#[derive(Clone)]
pub struct Offered(Arc<dyn Offer>);

impl Offered {
    #[cfg_attr(
        not(windows),
        allow(dead_code, reason = "made by the Windows drop target and the tests")
    )]
    pub fn new(offer: impl Offer + 'static) -> Self {
        Self(Arc::new(offer))
    }

    pub fn open(&self) -> Option<Box<dyn Source>> {
        self.0.open()
    }
}

impl fmt::Debug for Offered {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Offered")
    }
}

/// What another program dropped onto the main window.
#[derive(Debug, Clone)]
#[cfg_attr(
    not(windows),
    allow(dead_code, reason = "made by the Windows drop target only")
)]
pub enum Dropped {
    /// Files with paths.
    Files(Vec<PathBuf>),
    /// Virtual files.
    Virtual(Offered),
}

/// Every drop on the main window from now on. Elsewhere none: files arrive as the window's own
/// events there.
#[cfg(windows)]
pub fn drops() -> Task<Dropped> {
    super::windows::drop_target::install()
}

/// Every drop on the main window from now on. Elsewhere none: files arrive as the window's own
/// events there.
#[cfg(not(windows))]
pub fn drops() -> Task<Dropped> {
    Task::none()
}

/// The virtual files on the clipboard, if it holds any.
#[cfg(windows)]
pub fn on_clipboard() -> Option<Offered> {
    super::windows::drop_target::on_clipboard()
}

/// The virtual files on the clipboard, if it holds any.
#[cfg(not(windows))]
pub fn on_clipboard() -> Option<Offered> {
    None
}

#[cfg(test)]
#[path = "virtual_files_tests.rs"]
pub mod tests;
