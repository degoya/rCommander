//! The order of a panel's entries: directories first, then by a key - name, extension, size,
//! date, creation, last access or comment (RC-100-90) - with names compared naturally (`file2` before `file10`) and without regard to case,
//! as in Total Commander. Names follow Windows' word sort, as Total Commander shows them:
//! punctuation and symbols (`_`, `$`, `[`, ...) before digits, digits before letters, and the
//! hyphen and the apostrophe count only between names that are otherwise equal - so
//! `--- incoming ---` sorts as ` incoming ` would, before `$RECYCLE.BIN` (owner, 2026-10-19).
//! Accents, too, count only there: a letter sorts by its base, an umlaut at its vowel and the
//! sharp s as `ss`, as in Explorer (RC-110-84, `sort/fold.rs`). Two ASCII names, which have no
//! accents, are compared in one pass of their bytes (RC-110-93, `sort/ascii.rs`).
//!
//! `sort.names` chooses another order (owner, 2026-10-19): the byte order of Linux' `ls` in the C
//! locale (case counts, symbols by their code), or each by the panel's target - Windows' on the
//! drives of this Windows machine, Linux' on SSH, FTP and inside WSL ([`names_for`]).
//! `sort.numbers_by_value` switches the natural order of digits off for both, and
//! `sort.folders_by_name` keeps the folders from A to Z whatever the files are sorted by
//! (RC-130-70). The engine holds them for the process ([`set_names`], [`set_folders_by_name`]), as
//! it reads them from the settings.

use std::{
    cmp::Ordering,
    sync::atomic::{AtomicBool, AtomicU8, Ordering as Atomic},
};

use fold::{Cursor, Read};
use rc_rename::split_name;
use rc_vfs::{BackendId, Entry, EntryKind, VfsPath, parse_wsl_unc};
use serde::{Deserialize, Serialize};

mod ascii;
mod fold;
mod off_thread;

pub(crate) use off_thread::{OFF_THREAD, sorted, sorted_copy};

/// What a panel sorts by.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortKey {
    #[default]
    Name,
    Ext,
    Size,
    Date,
    /// The creation time (a column set's `created`, RC-100-90).
    Created,
    /// The last access (a column set's `accessed`).
    Accessed,
    /// The comment of `descript.ion` (a column set's `comment`); sorted as the name until the
    /// panel has read the comments ([`sort_by_comments`]).
    Comment,
    /// A content plugin's field (RC-120-42); sorted as the name until every file's value is
    /// there (`columns/content/order.rs`).
    Plugin(crate::columns::PluginField),
}

impl SortKey {
    /// Whether the key starts out descending: the largest and the newest first, as in Total
    /// Commander; names, extensions and comments start from A. A plugin's field says itself how
    /// it starts (`Engine::sort` asks), and starts from A here.
    #[must_use]
    pub fn descending_first(self) -> bool {
        matches!(
            self,
            Self::Size | Self::Date | Self::Created | Self::Accessed
        )
    }
}

/// A key and its direction.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SortOrder {
    /// Written `by`, since the MCP mask hides the value of every field named `key`; read as `key`
    /// too, as versions before 0.47 stored it.
    #[serde(rename = "by", alias = "key")]
    pub key: SortKey,
    pub descending: bool,
}

impl SortOrder {
    /// The order after choosing `key`, as a click on a column header or Ctrl+F3 to F6 does: the
    /// same key again turns the direction around, another key starts in its first direction.
    #[must_use]
    pub fn choose(self, key: SortKey) -> Self {
        let descending = if key == self.key {
            !self.descending
        } else {
            key.descending_first()
        };
        Self { key, descending }
    }
}

/// Which order names follow (`sort.names`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum NameOrder {
    /// Windows' word sort, as Total Commander shows it.
    #[default]
    Windows,
    /// The byte order of `ls` in the C locale.
    Linux,
    /// Windows' on this Windows machine's drives, Linux' on servers and inside WSL.
    ByTarget,
}

impl NameOrder {
    /// The stored value: `windows`, `linux` or `by_target`; anything else is Windows'.
    #[must_use]
    pub fn from_setting(value: &str) -> Self {
        match value {
            "linux" => Self::Linux,
            "by_target" => Self::ByTarget,
            _ => Self::Windows,
        }
    }
}

/// How names compare in one panel: [`NameOrder`] resolved for its target - and whether its
/// folders follow the names alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Names {
    /// Linux' byte order, else Windows' word sort.
    pub linux: bool,
    /// Runs of digits by their value.
    pub numbers: bool,
    /// The folders from A to Z, whatever the key and its direction (`sort.folders_by_name`).
    pub folders_by_name: bool,
}

impl Names {
    /// Windows' word sort with numbers by value: the default, Total Commander's.
    pub const WINDOWS: Self = Self {
        linux: false,
        numbers: true,
        folders_by_name: false,
    };
}

static ORDER: AtomicU8 = AtomicU8::new(0);
static NUMBERS: AtomicBool = AtomicBool::new(true);
static FOLDERS_BY_NAME: AtomicBool = AtomicBool::new(false);

/// The order names follow from now on, for the whole process.
pub fn set_names(order: NameOrder, numbers: bool) {
    let order = match order {
        NameOrder::Windows => 0,
        NameOrder::Linux => 1,
        NameOrder::ByTarget => 2,
    };
    ORDER.store(order, Atomic::Relaxed);
    NUMBERS.store(numbers, Atomic::Relaxed);
}

/// Whether folders keep to their names from now on, for the whole process.
pub fn set_folders_by_name(on: bool) {
    FOLDERS_BY_NAME.store(on, Atomic::Relaxed);
}

/// How names compare in a panel showing `path`.
#[must_use]
pub fn names_for(path: &VfsPath) -> Names {
    let linux = match ORDER.load(Atomic::Relaxed) {
        0 => false,
        1 => true,
        _ => linux_target(path),
    };
    Names {
        linux,
        numbers: NUMBERS.load(Atomic::Relaxed),
        folders_by_name: FOLDERS_BY_NAME.load(Atomic::Relaxed),
    }
}

/// Whether `path` lies on a Linux system: a server, a WSL distribution, or this machine when it
/// is no Windows machine; an archive goes by where its file lies.
fn linux_target(path: &VfsPath) -> bool {
    match &path.backend {
        BackendId::Sftp { .. } | BackendId::Ftp { .. } => true,
        BackendId::Archive { outer, .. } => linux_target(outer),
        _ => !cfg!(windows) || parse_wsl_unc(&path.path).is_some(),
    }
}

/// What follows the last dot of a file's name - never of a directory, and not the leading dot of
/// a hidden file such as `.bashrc`. In a flat view the name carries its folders
/// (`sub.d\file`); only the last part counts.
#[must_use]
pub fn extension(entry: &Entry) -> &str {
    if entry.is_dir_like() || entry.kind == EntryKind::Other {
        return "";
    }
    let start = entry
        .name
        .rfind(std::path::is_separator)
        .map_or(0, |separator| separator + 1);
    split_name(&entry.name[start..]).1
}

/// `a` against `b` ignoring case, runs of digits compared by their value: `file2` < `File10`;
/// hyphens and apostrophes decide only between names equal without them, as in Windows.
#[must_use]
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    compare_names(a, b, Names::WINDOWS)
}

/// `a` against `b` in the order `names` says: Windows' word sort ignoring case, or Linux' byte
/// order; runs of digits by their value with `names.numbers`.
#[must_use]
pub fn compare_names(a: &str, b: &str, names: Names) -> Ordering {
    match (names.linux, names.numbers) {
        (true, false) => a.cmp(b),
        (true, true) => byte_cmp(a, b),
        // Equal names are equal in every pass; ASCII names take one pass of bytes, the rest -
        // and what the bytes leave open - the passes below (RC-110-93).
        (false, _) if a == b => Ordering::Equal,
        (false, numbers) => {
            ascii::compare(a, b, numbers).unwrap_or_else(|| word_order(a, b, numbers))
        }
    }
}

/// `a` against `b` in Windows' word sort: its passes, each deciding only where the one before
/// found a tie ([`Read`]).
fn word_order(a: &str, b: &str, numbers: bool) -> Ordering {
    word_cmp(a, b, Read::Base, numbers)
        .then_with(|| word_cmp(a, b, Read::Accents, numbers))
        .then_with(|| word_cmp(a, b, Read::Raw, numbers))
}

/// `a` against `b` by their characters' codes - UTF-8's byte order -, runs of digits by value.
fn byte_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a, b);
    loop {
        let (Some(x), Some(y)) = (a.chars().next(), b.chars().next()) else {
            return a.is_empty().cmp(&b.is_empty()).reverse();
        };
        if x.is_ascii_digit() && y.is_ascii_digit() {
            let (order, x_rest, y_rest) = digits_cmp(a, b);
            if order != Ordering::Equal {
                return order;
            }
            (a, b) = (x_rest, y_rest);
        } else {
            let order = x.cmp(&y);
            if order != Ordering::Equal {
                return order;
            }
            (a, b) = (&a[x.len_utf8()..], &b[y.len_utf8()..]);
        }
    }
}

/// The leading runs of digits of `a` and `b` by their value, and what follows each.
fn digits_cmp<'a, 'b>(a: &'a str, b: &'b str) -> (Ordering, &'a str, &'b str) {
    let (x_digits, x_rest) = split_digits(a);
    let (y_digits, y_rest) = split_digits(b);
    let x_value = x_digits.trim_start_matches('0');
    let y_value = y_digits.trim_start_matches('0');
    let order = x_value
        .len()
        .cmp(&y_value.len())
        .then_with(|| x_value.cmp(y_value));
    (order, x_rest, y_rest)
}

/// The characters Windows' word sort passes over: they decide only a tie.
fn ignored(c: char) -> bool {
    matches!(c, '-' | '\'')
}

/// `a` against `b` in one pass of Windows' word sort ([`Read`]), runs of digits by their value
/// with `numbers`.
fn word_cmp(a: &str, b: &str, read: Read, numbers: bool) -> Ordering {
    let (mut a, mut b) = (Cursor::new(a, read), Cursor::new(b, read));
    loop {
        match read {
            Read::Base => {
                let skip = |c: char| ignored(c) || fold::mark(c);
                a.skip(skip);
                b.skip(skip);
            }
            Read::Accents => {
                a.skip(ignored);
                b.skip(ignored);
            }
            Read::Raw => {}
        }
        if numbers && a.at_digit() && b.at_digit() {
            let (order, x_rest, y_rest) = digits_cmp(a.rest, b.rest);
            if order != Ordering::Equal {
                return order;
            }
            (a.rest, b.rest) = (x_rest, y_rest);
            continue;
        }
        let (x, y) = (a.next_char(), b.next_char());
        let (Some(x), Some(y)) = (x, y) else {
            // The shorter name first; equal when both ended.
            return x.is_none().cmp(&y.is_none()).reverse();
        };
        let order = class(x)
            .cmp(&class(y))
            .then_with(|| symbol_rank(x).cmp(&symbol_rank(y)))
            .then_with(|| caseless_cmp(x, y));
        if order != Ordering::Equal {
            return order;
        }
    }
}

/// `x` against `y` without regard to case; ASCII without the Unicode tables.
fn caseless_cmp(x: char, y: char) -> Ordering {
    if x.is_ascii() && y.is_ascii() {
        x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase())
    } else {
        x.to_lowercase().cmp(y.to_lowercase())
    }
}

/// Where a character stands in Windows' order: symbols and punctuation, then digits, then
/// letters (any script); a hyphen or an apostrophe, deciding a tie, after all of them, and an
/// accent ([`fold::mark`]) last, so a name without it comes first.
fn class(c: char) -> u8 {
    if ignored(c) {
        3
    } else if c.is_ascii_digit() {
        1
    } else if fold::mark(c) {
        4
    } else if c.is_alphanumeric() {
        2
    } else {
        0
    }
}

/// The ASCII symbols in the order Windows sorts them; other symbols follow by code point.
const SYMBOLS: &str = " !\"#$%&()*,./:;?@[\\]^_`{|}~+<=>";

/// A symbol's place among the symbols; letters and digits all rank alike here.
fn symbol_rank(c: char) -> u32 {
    if class(c) != 0 {
        return 0;
    }
    SYMBOLS.find(c).map_or(u32::from(c) + 128, |at| {
        u32::try_from(at).unwrap_or(u32::MAX)
    })
}

/// The leading ASCII digits of `text` and the rest.
fn split_digits(text: &str) -> (&str, &str) {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    text.split_at(end)
}

/// Sorts `entries` in panel order: directories (and links to them) first, then by `order`, names
/// as `names` compares them. Directories have no extension and no size of their own, so by those
/// keys they stay in name order - by every key with `names.folders_by_name`; equal keys fall back
/// to the name, so the order is total.
pub fn sort_entries(entries: &mut [Entry], order: SortOrder, names: Names) {
    entries.sort_unstable_by(|a, b| panel_cmp(a, b, order, names));
}

/// `entries`, in panel order, with the folders at its head sorted by their counted size in
/// `counted` (the key [`SortKey::Size`], RC-120-16), as Total Commander sorts them once
/// Alt+Shift+Enter or Space counted them: a folder not counted (yet) as smaller than any counted
/// one, equal sizes in the order they had. `None` when they are in that order already, so a
/// batch of sizes that changes no order costs no copy.
pub(crate) fn dirs_by_size(
    entries: &[Entry],
    descending: bool,
    counted: impl Fn(&str) -> Option<u64>,
) -> Option<Vec<Entry>> {
    let order = |a: &Entry, b: &Entry| {
        let by_size = counted(&a.name).cmp(&counted(&b.name));
        if descending {
            by_size.reverse()
        } else {
            by_size
        }
    };
    let dirs = entries.partition_point(Entry::is_dir_like);
    let (folders, files) = entries.split_at(dirs);
    if folders.is_sorted_by(|a, b| order(a, b) != Ordering::Greater) {
        return None;
    }
    let mut sorted = folders.to_vec();
    sorted.sort_by(order);
    sorted.extend_from_slice(files);
    Some(sorted)
}

/// `entries` in panel order by their comments in `comments` (the key [`SortKey::Comment`]):
/// directories first, then by comment as names compare - an entry without one as an empty text,
/// first - and equal comments by name; the directories by name alone with
/// `names.folders_by_name`. Each comment is looked up once, not per comparison.
pub(crate) fn sort_by_comments(
    entries: Vec<Entry>,
    descending: bool,
    names: Names,
    comments: &crate::columns::FolderComments,
) -> Vec<Entry> {
    let mut keyed: Vec<(String, Entry)> = entries
        .into_iter()
        .map(|entry| (comments.get(&entry.name).unwrap_or("").to_owned(), entry))
        .collect();
    keyed.sort_by(|(a_comment, a), (b_comment, b)| {
        let (a_dir, b_dir) = (a.is_dir_like(), b.is_dir_like());
        b_dir.cmp(&a_dir).then_with(|| {
            if a_dir && names.folders_by_name {
                return by_names(a, b, names);
            }
            let by_comment =
                compare_names(a_comment, b_comment, names).then_with(|| by_names(a, b, names));
            if descending {
                by_comment.reverse()
            } else {
                by_comment
            }
        })
    });
    keyed.into_iter().map(|(_, entry)| entry).collect()
}

/// The panel order of [`sort_entries`] for two entries.
pub(crate) fn panel_cmp(a: &Entry, b: &Entry, order: SortOrder, names: Names) -> Ordering {
    let (a_dir, b_dir) = (a.is_dir_like(), b.is_dir_like());
    b_dir.cmp(&a_dir).then_with(|| {
        let by_name = a_dir
            && b_dir
            && (names.folders_by_name || matches!(order.key, SortKey::Ext | SortKey::Size));
        if by_name {
            by_names(a, b, names)
        } else if order.descending {
            compare(a, b, order.key, names).reverse()
        } else {
            compare(a, b, order.key, names)
        }
    })
}

/// `sorted`, in panel order already, with `fresh` sorted in: the merge of the two, so a listing
/// that grows sorts only what is new (RC-080-70). Entries are moved, never cloned.
pub(crate) fn merge_sorted(
    sorted: Vec<Entry>,
    mut fresh: Vec<Entry>,
    order: SortOrder,
    names: Names,
) -> Vec<Entry> {
    if fresh.is_empty() {
        return sorted;
    }
    sort_entries(&mut fresh, order, names);
    if sorted.is_empty() {
        return fresh;
    }
    let mut merged = Vec::with_capacity(sorted.len() + fresh.len());
    let (mut old, mut new) = (sorted.into_iter().peekable(), fresh.into_iter().peekable());
    loop {
        let take_old = match (old.peek(), new.peek()) {
            (Some(a), Some(b)) => panel_cmp(a, b, order, names) != Ordering::Greater,
            (Some(_), None) => true,
            (None, Some(_)) => false,
            (None, None) => return merged,
        };
        let next = if take_old { old.next() } else { new.next() };
        merged.extend(next);
    }
}

fn compare(a: &Entry, b: &Entry, key: SortKey, names: Names) -> Ordering {
    let by_key = match key {
        SortKey::Name => Ordering::Equal,
        SortKey::Ext => compare_names(extension(a), extension(b), names),
        SortKey::Size => a.size.cmp(&b.size),
        SortKey::Date => a.modified.cmp(&b.modified),
        SortKey::Created => a.created.cmp(&b.created),
        SortKey::Accessed => a.accessed.cmp(&b.accessed),
        // The comments are the panel's, not the entry's: by name until they are read.
        // So are a plugin's values.
        SortKey::Comment | SortKey::Plugin(_) => Ordering::Equal,
    };
    by_key.then_with(|| by_names(a, b, names))
}

pub(crate) fn by_names(a: &Entry, b: &Entry, names: Names) -> Ordering {
    compare_names(&a.name, &b.name, names).then_with(|| a.name.cmp(&b.name))
}

#[cfg(test)]
mod folders_tests;
#[cfg(test)]
#[path = "sort_tests.rs"]
mod tests;
