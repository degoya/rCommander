//! The list of virtual files as another program writes it, and a rebuilt source for the tests of
//! the store and of the window.

use std::{
    collections::HashMap,
    io,
    sync::{Mutex, mpsc},
    time::{Duration, SystemTime},
};

use super::*;

/// An entry as a source describes it.
#[derive(Clone, Default)]
pub struct Entry {
    pub name: String,
    pub folder: bool,
    pub size: Option<u64>,
    pub written: Option<u64>,
}

pub fn file(name: &str, size: impl Into<Option<u64>>) -> Entry {
    Entry {
        name: name.to_owned(),
        size: size.into(),
        ..Entry::default()
    }
}

pub fn folder(name: &str) -> Entry {
    Entry {
        name: name.to_owned(),
        folder: true,
        ..Entry::default()
    }
}

/// The `FILEGROUPDESCRIPTORW` block of `entries`.
pub fn encode(entries: &[Entry]) -> Vec<u8> {
    let mut bytes = u32::try_from(entries.len())
        .expect("few entries")
        .to_le_bytes()
        .to_vec();
    for entry in entries {
        let mut one = vec![0_u8; DESCRIPTOR_LEN];
        let mut put = |at: usize, value: u32| one[at..at + 4].copy_from_slice(&value.to_le_bytes());
        let mut flags = HAS_ATTRIBUTES;
        put(ATTRIBUTES_AT, if entry.folder { DIRECTORY } else { 0x80 });
        if let Some(size) = entry.size {
            flags |= HAS_SIZE;
            put(SIZE_HIGH_AT, (size >> 32) as u32);
            put(SIZE_LOW_AT, size as u32);
        }
        if let Some(written) = entry.written {
            flags |= HAS_WRITTEN;
            put(WRITTEN_AT, written as u32);
            put(WRITTEN_AT + 4, (written >> 32) as u32);
        }
        put(0, flags);
        for (at, unit) in entry.name.encode_utf16().take(260).enumerate() {
            one[NAME_AT + 2 * at..][..2].copy_from_slice(&unit.to_le_bytes());
        }
        bytes.extend(one);
    }
    bytes
}

/// What a rebuilt source does when it is asked for a file.
pub enum Gives {
    /// These bytes as a stream, which states the size.
    Stream(Vec<u8>, Option<u64>),
    /// These bytes as a block of memory.
    Block(Vec<u8>),
    /// These bytes, then an error.
    Breaks(Vec<u8>),
    /// These bytes, once the sender is gone: a program that takes its time.
    Slow(Vec<u8>),
    /// Nothing before the sender is gone, then an error: a program that hangs.
    Hangs,
    /// A whole mail of these bytes, each written `usize` times, one after the other.
    Mail(&'static [u8], u64),
    /// A storage that is no mail, found out after some bytes.
    NoMail,
    OtherForm,
    Fails,
}

/// A rebuilt source: its list, and what it gives by the place in the list.
#[derive(Default)]
pub struct Fake {
    pub list: Vec<u8>,
    pub gives: HashMap<usize, Gives>,
    pub hang: Mutex<Option<mpsc::Receiver<()>>>,
    /// What [`Source::finish`] was told.
    pub finished: Mutex<Vec<bool>>,
    pub zone: Option<u32>,
}

impl Fake {
    /// A source of `entries`, each file with the bytes given and stating their length.
    pub fn of(entries: &[(Entry, &[u8])]) -> Self {
        let list: Vec<Entry> = entries.iter().map(|(entry, _)| entry.clone()).collect();
        Self {
            list: encode(&list),
            gives: entries
                .iter()
                .enumerate()
                .map(|(at, (_, bytes))| (at, Gives::Stream(bytes.to_vec(), None)))
                .collect(),
            ..Self::default()
        }
    }
}

/// Waits for the sender, then ends without a byte.
struct Waiting<'a>(&'a Mutex<Option<mpsc::Receiver<()>>>);

impl Read for Waiting<'_> {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        if let Some(until) = self.0.lock().expect("hang").take() {
            let _ = until.recv();
        }
        Ok(0)
    }
}

struct Hanging<'a>(&'a Mutex<Option<mpsc::Receiver<()>>>);

impl Read for Hanging<'_> {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        if let Some(until) = self.0.lock().expect("hang").take() {
            let _ = until.recv();
        }
        Err(io::Error::other("gone"))
    }
}

impl mail::Storage for &Gives {
    fn save(&self, to: &Arc<mail::Target>) -> Result<(), mail::SaveError> {
        let (bytes, times) = match self {
            Gives::Mail(bytes, times) => (*bytes, *times),
            _ => (&b"other"[..], 1),
        };
        for at in 0..times {
            // As a compound file is: the start last.
            let place = (times - 1 - at) * bytes.len() as u64;
            to.write_at(place, bytes)
                .map_err(|_| mail::SaveError::Failed)?;
        }
        if matches!(self, Gives::Mail(..)) {
            Ok(())
        } else {
            Err(mail::SaveError::NoMail)
        }
    }
}

impl Source for Fake {
    fn listing(&self) -> Result<Listing, ListError> {
        decode(&self.list)
    }

    fn open(&self, item: &Item) -> Result<Handout<'_>, OpenError> {
        let (reader, extent): (Box<dyn Read + '_>, _) = match &self.gives[&item.index] {
            Gives::Stream(bytes, own) => (Box::new(bytes.as_slice()), Extent::Stream(*own)),
            Gives::Block(bytes) => (
                Box::new(bytes.as_slice()),
                Extent::Block(bytes.len() as u64),
            ),
            Gives::Breaks(bytes) => (
                Box::new(bytes.as_slice().chain(Hanging(&self.hang))),
                Extent::Stream(None),
            ),
            Gives::Slow(bytes) => (
                Box::new(Waiting(&self.hang).chain(bytes.as_slice())),
                Extent::Stream(None),
            ),
            Gives::Hangs => (Box::new(Hanging(&self.hang)), Extent::Stream(None)),
            gives @ (Gives::Mail(..) | Gives::NoMail) => {
                return Ok(Handout::Storage(Box::new(gives)));
            }
            Gives::OtherForm => return Err(OpenError::OtherForm),
            Gives::Fails => return Err(OpenError::Failed),
        };
        Ok(Handout::File(Contents { reader, extent }))
    }

    fn zone(&self) -> Option<u32> {
        self.zone
    }

    fn finish(&self, taken: bool) {
        self.finished.lock().expect("finished").push(taken);
    }
}

impl Source for Arc<Fake> {
    fn listing(&self) -> Result<Listing, ListError> {
        self.as_ref().listing()
    }
    fn open(&self, item: &Item) -> Result<Handout<'_>, OpenError> {
        self.as_ref().open(item)
    }
    fn zone(&self) -> Option<u32> {
        self.zone
    }
    fn finish(&self, taken: bool) {
        self.as_ref().finish(taken);
    }
}

impl Offer for Arc<Fake> {
    fn open(&self) -> Option<Box<dyn Source>> {
        Some(Box::new(Self::clone(self)))
    }
}

fn paths(listing: &Listing) -> Vec<String> {
    listing
        .items
        .iter()
        .map(|item| item.path.to_string_lossy().replace('\\', "/"))
        .collect()
}

#[test]
fn a_list_keeps_its_folders_sizes_and_times() {
    // 2026-12-27 00:00:00 UTC as a FILETIME.
    let unix = 1_798_329_600_u64;
    let entries = [
        folder("docs"),
        Entry {
            written: Some((unix + 11_644_473_600) * 10_000_000),
            ..file("docs\\sub\\a.txt", 5_000_000_000)
        },
        file("b.txt", None),
    ];
    let mut bytes = encode(&entries);
    // Global memory is rounded up.
    bytes.extend([0xAA; 13]);
    let listing = decode(&bytes).expect("a list");
    assert_eq!(paths(&listing), ["docs", "docs/sub/a.txt", "b.txt"]);
    assert_eq!(listing.refused, 0);
    assert!(listing.items[0].folder && !listing.items[1].folder);
    assert_eq!(listing.items[1].size, Some(5_000_000_000));
    assert_eq!(
        listing.items[1].modified,
        Some(SystemTime::UNIX_EPOCH + Duration::from_secs(unix))
    );
    assert_eq!((listing.items[2].size, listing.items[2].index), (None, 2));
}

#[test]
fn no_name_leads_out_of_the_folder_or_to_a_device() {
    let bad = [
        "",
        "..",
        "..\\x.txt",
        "a\\..\\..\\x.txt",
        "a/../x.txt",
        "\\x.txt",
        "\\\\server\\share\\x.txt",
        "\\\\?\\C:\\x.txt",
        "C:\\x.txt",
        "C:x.txt",
        "a\\\\b.txt",
        "x.txt:Zone.Identifier",
        "nul",
        "a\\CON.txt",
        "com1.log",
        "x.txt.",
        "x.txt ",
        "a \\x.txt",
        "a\u{202e}txt.exe",
        "a\u{1}b",
        "wh?t",
    ];
    let entries: Vec<Entry> = bad.iter().map(|name| file(name, 1)).collect();
    let listing = decode(&encode(&entries)).expect("a list");
    assert_eq!(paths(&listing), Vec::<String>::new());
    assert_eq!(listing.refused, bad.len());
}

#[test]
fn a_mail_keeps_its_place_under_a_changed_name() {
    let entries = [
        file("Re.msg", None),
        file("RE.msg", None),
        file("RE: 1/2.msg", None),
        file("..\\..\\x.msg", None),
        folder("..\\y.msg"),
        file("wh?t.txt", None),
    ];
    let listing = decode(&encode(&entries)).expect("a list");
    assert_eq!(
        paths(&listing),
        ["Re.msg", "RE.msg", "RE_ 1_2.msg", ".._.._x.msg"]
    );
    let only: Vec<bool> = listing.items.iter().map(|item| item.mail_only).collect();
    assert_eq!(only, [false, true, true, true]);
    assert_eq!(listing.refused, 2);
}

#[test]
fn a_name_that_is_no_unicode_or_has_no_end_is_handled() {
    let mut bytes = encode(&[file("ab", 1), file(&"n".repeat(260), 1)]);
    bytes[4 + NAME_AT..][..2].copy_from_slice(&0xD800_u16.to_le_bytes());
    let listing = decode(&bytes).expect("a list");
    // The second one fills its field without a NUL and is longer than a name may be.
    assert_eq!((listing.items.len(), listing.refused), (0, 2));
}

#[test]
fn names_that_meet_on_windows_are_taken_once() {
    let entries = [
        file("A.txt", 1),
        file("a.TXT", 1),
        file("a.txt\\below", 1),
        file("dir\\one", 1),
        folder("DIR"),
        folder("dir\\"),
        file("dir", 1),
    ];
    let listing = decode(&encode(&entries)).expect("a list");
    assert_eq!(paths(&listing), ["A.txt", "dir/one", "DIR", "dir"]);
    assert_eq!(listing.refused, 3);
}

#[test]
fn a_list_that_lies_about_its_count_is_none() {
    assert_eq!(decode(&[]), Err(ListError::Unreadable));
    assert_eq!(decode(&[1, 0]), Err(ListError::Unreadable));
    let mut short = encode(&[file("a", 1), file("b", 1)]);
    short.pop();
    assert_eq!(decode(&short), Err(ListError::Unreadable));
    assert_eq!(decode(&u32::MAX.to_le_bytes()), Err(ListError::TooMany));
    assert_eq!(decode(&[0; 4]), Ok(Listing::default()));
}
