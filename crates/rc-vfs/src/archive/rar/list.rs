//! The technical listing of an UnRAR program (`unrar lt`), read into entries (RC-120-08).
//!
//! UnRAR prints one block per entry, `<label>: <value>` per line with the label right-aligned,
//! and a blank line between blocks. A localised UnRAR translates the labels, so an entry is found
//! by its shape, not by its words: a block whose lines include an attribute string - Windows'
//! `..A.D..` (`ICADSHR`) or Unix' `drwxr-xr-x` - is an entry, its first value the name, the first
//! number after it the unpacked size and the number right after that the packed size. Only the
//! labels UnRAR never translates are read by name (`mtime`, a checksum `... MAC` of an encrypted
//! RAR 5 entry), and the English `Type`, `Target` and `Flags` where they help. Every name is
//! cleaned later by `safety.rs`, like every other format's.

use jiff::civil::DateTime;

/// Lines one block may have; more is no listing of UnRAR's.
const MAX_BLOCK_LINES: usize = 64;

/// What the listing says about one entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// The name as UnRAR shows it, with the separators of the machine it runs on.
    pub name: String,
    pub kind: ListedKind,
    /// The unpacked size; `None` where the archive does not know it (packed from a stream).
    pub size: Option<u64>,
    pub packed: Option<u64>,
    /// The modification time as UnRAR prints it: the local time of this machine.
    pub modified: Option<DateTime>,
    /// The Unix permission bits, for an entry packed on Unix.
    pub mode: Option<u32>,
    pub readonly: bool,
    pub hidden: bool,
    /// Its data (or its name) is encrypted.
    pub encrypted: bool,
}

/// The kind of a listed entry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ListedKind {
    #[default]
    File,
    Dir,
    /// A symbolic link and its target, where UnRAR names it.
    Symlink(String),
    /// A hard link, a junction or a file reference: not read.
    Other,
}

/// The listing read line by line: [`Parser::push`] each line as it arrives, then
/// [`Parser::finish`].
#[derive(Debug, Default)]
pub struct Parser {
    block: Vec<(String, String)>,
    /// The block has more lines than any of UnRAR's: it is skipped to its end.
    overlong: bool,
}

impl Parser {
    /// Takes one line (without its line break); the entry a block it ends described, if any.
    pub fn push(&mut self, line: &str) -> Option<Listed> {
        let line = line
            .trim_end_matches(['\r', '\n'])
            .trim_start_matches('\u{feff}');
        if line.trim().is_empty() {
            return self.end_block();
        }
        let Some((label, value)) = line.split_once(": ") else {
            // A line of no block (UnRAR's banner) ends the one before.
            return self.end_block();
        };
        let label = label.trim();
        // A new `Name` always starts a new entry, also without the blank line between.
        let ended = if label == "Name" && !self.block.is_empty() {
            self.end_block()
        } else {
            None
        };
        if self.block.len() >= MAX_BLOCK_LINES {
            self.overlong = true;
        } else {
            self.block.push((label.to_owned(), value.to_owned()));
        }
        ended
    }

    /// The entry of the last block, if it was one.
    pub fn finish(mut self) -> Option<Listed> {
        self.end_block()
    }

    fn end_block(&mut self) -> Option<Listed> {
        let block = std::mem::take(&mut self.block);
        if std::mem::take(&mut self.overlong) {
            return None;
        }
        entry(&block)
    }
}

/// Every entry of a whole listing: the fuzz target's way in (`rar_listing`).
#[must_use]
pub fn parse_listing(text: &str) -> Vec<Listed> {
    let mut parser = Parser::default();
    let mut entries: Vec<Listed> = text.lines().filter_map(|line| parser.push(line)).collect();
    entries.extend(parser.finish());
    entries
}

/// The entry `block` describes; `None` for a block that is none (the archive's own lines).
fn entry(block: &[(String, String)]) -> Option<Listed> {
    let (_, name) = block.first()?;
    if name.is_empty() {
        return None;
    }
    let values = || block.iter().skip(1);
    let attributes = values().find_map(|(_, value)| Attributes::parse(value));
    let unknown = values().any(|(label, value)| label == "Attributes" && value == "?");
    if attributes.is_none() && !unknown {
        return None;
    }
    let attributes = attributes.unwrap_or_default();
    let numbers: Vec<&str> = values().map(|(_, value)| value.as_str()).collect();
    let at = numbers.iter().position(|value| size_like(value));
    let size = at.and_then(|at| numbers[at].parse().ok());
    let packed = at
        .and_then(|at| numbers.get(at + 1))
        .and_then(|value| value.parse().ok());
    let english = |wanted: &str| {
        block
            .iter()
            .find(|(label, _)| label == wanted)
            .map(|(_, value)| value.to_ascii_lowercase())
    };
    let kind = match (attributes.kind, english("Type")) {
        (ListedKind::File, Some(kind)) if kind.contains("symbolic link") => {
            ListedKind::Symlink(target(block))
        }
        (ListedKind::File, Some(kind))
            if ["link", "junction", "reference"]
                .iter()
                .any(|word| kind.contains(word)) =>
        {
            ListedKind::Other
        }
        (ListedKind::Symlink(_), _) => ListedKind::Symlink(target(block)),
        (kind, _) => kind,
    };
    let encrypted = block.iter().any(|(label, _)| label.ends_with(" MAC"))
        || english("Flags").is_some_and(|flags| flags.contains("encrypted"));
    let modified = block
        .iter()
        .find(|(label, _)| label == "mtime")
        .and_then(|(_, value)| time(value));
    Some(Listed {
        name: name.clone(),
        kind,
        size,
        packed,
        modified,
        mode: attributes.mode,
        readonly: attributes.readonly,
        hidden: attributes.hidden,
        encrypted,
    })
}

/// The link target UnRAR names under `Target`; empty where it names none.
fn target(block: &[(String, String)]) -> String {
    block
        .iter()
        .find(|(label, _)| label == "Target")
        .map(|(_, value)| value.clone())
        .unwrap_or_default()
}

/// A size as UnRAR prints it: digits, or `?` for one the archive does not know.
fn size_like(value: &str) -> bool {
    value == "?"
        || (!value.is_empty() && value.len() <= 20 && value.bytes().all(|b| b.is_ascii_digit()))
}

/// `2024-05-17 12:34:56,123456789`; the seconds and the fraction may be missing.
fn time(value: &str) -> Option<DateTime> {
    let (date, clock) = value.trim().split_once(' ')?;
    let mut date = date.split('-').map(str::parse::<i32>);
    let (year, month, day) = (date.next()?.ok()?, date.next()?.ok()?, date.next()?.ok()?);
    let (clock, fraction) = clock.split_once([',', '.']).unwrap_or((clock, ""));
    let mut clock = clock.split(':').map(str::parse::<i8>);
    let hour = clock.next()?.ok()?;
    let minute = clock.next()?.ok()?;
    let second = clock.next().transpose().ok()?.unwrap_or(0);
    let digits: String = fraction.chars().take(9).collect();
    let nanos = if digits.is_empty() {
        0
    } else {
        format!("{digits:0<9}").parse::<i32>().ok()?
    };
    DateTime::new(
        i16::try_from(year).ok()?,
        i8::try_from(month).ok()?,
        i8::try_from(day).ok()?,
        hour,
        minute,
        second,
        nanos,
    )
    .ok()
}

/// What an attribute string says.
#[derive(Debug, Default)]
struct Attributes {
    kind: ListedKind,
    mode: Option<u32>,
    readonly: bool,
    hidden: bool,
}

impl Attributes {
    /// Windows' seven flags `ICADSHR` (a `.` for each one unset) or Unix' ten characters.
    fn parse(value: &str) -> Option<Self> {
        let chars: Vec<char> = value.chars().collect();
        match chars.len() {
            7 => Self::windows(&chars),
            10 => Self::unix(&chars),
            _ => None,
        }
    }

    fn windows(chars: &[char]) -> Option<Self> {
        const FLAGS: [char; 7] = ['I', 'C', 'A', 'D', 'S', 'H', 'R'];
        let fits = chars
            .iter()
            .zip(FLAGS)
            .all(|(&got, flag)| got == '.' || got == flag);
        fits.then(|| Self {
            kind: if chars[3] == 'D' {
                ListedKind::Dir
            } else {
                ListedKind::File
            },
            mode: None,
            readonly: chars[6] == 'R',
            hidden: chars[5] == 'H',
        })
    }

    fn unix(chars: &[char]) -> Option<Self> {
        let kind = match chars[0] {
            'd' => ListedKind::Dir,
            'l' => ListedKind::Symlink(String::new()),
            '-' => ListedKind::File,
            _ => return None,
        };
        let mut mode = 0;
        for (index, &got) in chars[1..].iter().enumerate() {
            let set = match index % 3 {
                0 => got == 'r',
                1 => got == 'w',
                _ => matches!(got, 'x' | 's' | 't'),
            };
            let unset = got == '-' || (index % 3 == 2 && matches!(got, 'S' | 'T'));
            if !set && !unset {
                return None;
            }
            if set {
                mode |= 1 << (8 - index);
            }
        }
        Some(Self {
            kind,
            mode: Some(mode),
            readonly: (mode & 0o222) == 0,
            hidden: false,
        })
    }
}

#[cfg(test)]
#[path = "list_tests.rs"]
mod tests;
