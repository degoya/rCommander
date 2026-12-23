//! A packer plugin: Unix `ar` archives (`.a`, `.ar`) opened like a folder, their members
//! extracted, a new archive packed, members added and deleted. rCommander hands the plugin the
//! archive file as a `source`; what the plugin lists appears in the panel, and every entry a person
//! copies out is written into the sink rCommander opens for it.
//!
//! What rCommander holds a packer to, so the plugin does not have to guess:
//!
//! - The plugin sees handles, never paths: the archive, the sink of an entry it was asked for,
//!   the file it was asked to pack. It reaches no network and no other file.
//! - `list` answers at most 4096 entries a call and an empty list at the end. An entry's index
//!   is its position in the whole listing; `extract` is asked by index.
//! - Names are checked by rCommander as those of a zip are: `..`, absolute paths, drive letters,
//!   control characters and reserved names never reach the disk, whatever the archive says.
//! - An entry's sink takes exactly the size the listing stated. Fewer or more bytes, a sink never
//!   finished or a crash in the middle: the entry is discarded, never left half-written.
//! - An archive is never changed in place: adding and deleting write a whole new one, which takes
//!   the old one's place once it is complete. Replacing a member is deleting it, then adding.
//! - A long call may run as long as bytes move; a call that moves none ends at the plugin's
//!   time limit.
//!
//! The logic is plain Rust over the shapes of `types.rs`; `src/guest.rs` translates it into the
//! contract.

pub mod types;

#[cfg(target_arch = "wasm32")]
mod guest;

use std::collections::BTreeSet;

use types::{Failure, FailureKind, Member, Sink, Source};

/// Not an ar archive; `locales/en.json` has the texts of the codes.
pub const NOT_AR: &str = "{{PLUGIN_ID}}.not_ar";
/// A header or a length that does not fit the file.
pub const BROKEN: &str = "{{PLUGIN_ID}}.broken";
/// GNU's or BSD's long member names, which this example does not read.
pub const LONG_NAMES: &str = "{{PLUGIN_ID}}.long_names";
/// A name an ar header cannot hold.
pub const NAME: &str = "{{PLUGIN_ID}}.name";

/// How every ar archive starts.
pub const MAGIC: &[u8; 8] = b"!<arch>\n";
/// The size of a member's header.
const HEADER: u32 = 60;
/// The most bytes one `read-at` or `write-at` moves.
const WINDOW: u32 = 1024 * 1024;
/// The longest name a header holds beside its closing `/`.
const MAX_NAME: usize = 15;

/// Exactly `length` bytes at `offset`; fewer is a damaged archive.
fn read_exact(src: &mut impl Source, offset: u64, length: u32) -> Result<Vec<u8>, Failure> {
    let bytes = src.read_at(offset, length)?;
    if bytes.len() == length as usize {
        Ok(bytes)
    } else {
        Err(Failure::bad(BROKEN))
    }
}

/// The decimal number a header field holds, padded with spaces.
fn number(field: &[u8]) -> Option<u64> {
    std::str::from_utf8(field).ok()?.trim().parse().ok()
}

/// The members of the archive behind `src`, in its order. GNU's symbol and name tables are
/// skipped: they are no files.
///
/// # Errors
///
/// The file is no ar archive, a header is damaged, a member is longer than the file, or the
/// archive uses long names.
pub fn members(src: &mut impl Source) -> Result<Vec<Member>, Failure> {
    let size = src.size();
    let magic = src.read_at(0, MAGIC.len() as u32)?;
    if magic != MAGIC {
        return Err(Failure::bad(NOT_AR));
    }
    let mut members = Vec::new();
    let mut at = MAGIC.len() as u64;
    while at < size {
        if src.should_stop() {
            return Err(Failure::of(FailureKind::Cancelled));
        }
        let header = read_exact(src, at, HEADER)?;
        if &header[58..60] != b"`\n" {
            return Err(Failure::bad(BROKEN));
        }
        let length = number(&header[48..58]).ok_or_else(|| Failure::bad(BROKEN))?;
        let offset = at + u64::from(HEADER);
        let end = offset
            .checked_add(length)
            .filter(|end| *end <= size)
            .ok_or_else(|| Failure::bad(BROKEN))?;
        // A member's contents are padded to an even length.
        at = end + (end & 1);
        let name = std::str::from_utf8(&header[..16])
            .map_err(|_| Failure::bad(BROKEN))?
            .trim_end();
        if matches!(name, "/" | "//" | "/SYM64/") {
            continue;
        }
        if name.starts_with('/') || name.starts_with("#1/") {
            return Err(Failure::bad(LONG_NAMES));
        }
        let name = name.strip_suffix('/').unwrap_or(name);
        if name.is_empty() {
            return Err(Failure::bad(BROKEN));
        }
        members.push(Member {
            name: name.to_owned(),
            offset,
            size: length,
            modified: number(&header[16..28]),
        });
    }
    Ok(members)
}

/// Copies `size` bytes of `src` from `offset` to `out` from `target`, window by window.
fn copy(
    src: &mut impl Source,
    offset: u64,
    size: u64,
    out: &mut impl Sink,
    target: u64,
) -> Result<(), Failure> {
    let mut done = 0_u64;
    while done < size {
        if src.should_stop() {
            return Err(Failure::of(FailureKind::Cancelled));
        }
        let want = u32::try_from(size - done).map_or(WINDOW, |left| left.min(WINDOW));
        let bytes = src.read_at(offset + done, want)?;
        if bytes.is_empty() {
            return Err(Failure::bad(BROKEN));
        }
        out.write_at(target + done, &bytes)?;
        done += bytes.len() as u64;
    }
    Ok(())
}

/// Writes the contents of `member` into `out`: exactly its listed size.
///
/// # Errors
///
/// The archive ends early, or a stream fails.
pub fn extract(src: &mut impl Source, member: &Member, out: &mut impl Sink) -> Result<(), Failure> {
    copy(src, member.offset, member.size, out, 0)
}

/// The header of a member `name` of `size` bytes, changed at `modified` (seconds since 1970).
///
/// # Errors
///
/// A name an ar header cannot hold: empty, longer than 15 bytes, with a `/`, a space or a
/// character outside printable ASCII; or a size of more than ten digits.
pub fn header(name: &str, size: u64, modified: u64) -> Result<Vec<u8>, Failure> {
    let plain = !name.is_empty()
        && name.len() <= MAX_NAME
        && name
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && byte != b'/');
    if !plain || size > 9_999_999_999 {
        return Err(Failure::bad(NAME).with("name", name));
    }
    let terminated = format!("{name}/");
    let modified = modified.min(999_999_999_999);
    Ok(format!(
        "{terminated:<16}{modified:<12}{:<6}{:<6}{:<8}{size:<10}`\n",
        0, 0, 100_644
    )
    .into_bytes())
}

/// A new archive being written into a sink.
pub struct Writer<S: Sink> {
    out: S,
    at: u64,
}

impl<S: Sink> Writer<S> {
    /// Starts the archive: its magic.
    ///
    /// # Errors
    ///
    /// The sink fails.
    pub fn new(mut out: S) -> Result<Self, Failure> {
        out.write_at(0, MAGIC)?;
        Ok(Self {
            out,
            at: MAGIC.len() as u64,
        })
    }

    /// Appends the member `name` with the `size` bytes of `contents`.
    ///
    /// # Errors
    ///
    /// The name fits no header ([`header`]), or a stream fails.
    pub fn member(
        &mut self,
        name: &str,
        size: u64,
        modified: u64,
        contents: &mut impl Source,
    ) -> Result<(), Failure> {
        let header = header(name, size, modified)?;
        self.out.write_at(self.at, &header)?;
        self.at += header.len() as u64;
        copy(contents, 0, size, &mut self.out, self.at)?;
        self.at += size;
        self.pad(size)
    }

    /// Appends `member` of the archive `base` as it is stored there, header included: what this
    /// plugin does not read of it - the owner, the mode - stays too.
    ///
    /// # Errors
    ///
    /// `base` ends early, or a stream fails.
    pub fn keep(&mut self, base: &mut impl Source, member: &Member) -> Result<(), Failure> {
        let stored = u64::from(HEADER) + member.size;
        let from = member.offset - u64::from(HEADER);
        copy(base, from, stored, &mut self.out, self.at)?;
        self.at += stored;
        self.pad(member.size)
    }

    /// Fills a member of `size` bytes up to an even length.
    fn pad(&mut self, size: u64) -> Result<(), Failure> {
        if size & 1 == 1 {
            self.out.write_at(self.at, b"\n")?;
            self.at += 1;
        }
        Ok(())
    }
}

/// Writes the archive behind `base` into `out` without the members at the places `gone` of its
/// listing; the writer goes on behind them. GNU's symbol table is left out: it names places in the
/// old archive, and `ranlib` makes a new one.
///
/// # Errors
///
/// As [`members`]; a place the listing does not have, or a stream that fails.
pub fn without<S: Sink>(
    base: &mut impl Source,
    out: S,
    gone: &[u64],
) -> Result<Writer<S>, Failure> {
    let members = members(base)?;
    if gone.iter().any(|place| *place >= members.len() as u64) {
        return Err(Failure::bad(BROKEN));
    }
    let gone: BTreeSet<u64> = gone.iter().copied().collect();
    let mut writer = Writer::new(out)?;
    for (place, member) in (0_u64..).zip(&members) {
        if !gone.contains(&place) {
            writer.keep(base, member)?;
        }
    }
    Ok(writer)
}

/// Seconds since 1970 as the contract's time: RFC 3339 in UTC, `2025-11-19T10:00:00+00:00`.
#[must_use]
pub fn rfc3339(seconds: u64) -> String {
    let days = seconds / 86_400;
    let rest = seconds % 86_400;
    // Howard Hinnant's `civil_from_days`, for days since 1970-01-01.
    let shifted = days + 719_468;
    let era = shifted / 146_097;
    let day_of_era = shifted % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}+00:00",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// The seconds since 1970 of the contract's time; `None` for a text that is none, or a time
/// before 1970.
#[must_use]
pub fn unix_seconds(text: &str) -> Option<u64> {
    let number = |range: std::ops::Range<usize>| text.get(range)?.parse::<u64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || year < 1970 {
        return None;
    }
    // Howard Hinnant's `days_from_civil`.
    let shifted_year = year - u64::from(month <= 2);
    let era = shifted_year / 400;
    let year_of_era = shifted_year % 400;
    let shifted_month = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = (era * 146_097 + day_of_era).checked_sub(719_468)?;
    let local = days * 86_400 + hour * 3600 + minute * 60 + second;
    // The offset after the seconds and their fraction: `Z`, `+hh:mm` or `-hh:mm`.
    let zone = text
        .get(19..)?
        .trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let offset = |sign: &str| {
        let rest = zone.strip_prefix(sign)?;
        Some(
            rest.get(0..2)?.parse::<u64>().ok()? * 3600 + rest.get(3..5)?.parse::<u64>().ok()? * 60,
        )
    };
    if zone == "Z" {
        Some(local)
    } else if let Some(east) = offset("+") {
        local.checked_sub(east)
    } else {
        offset("-").map(|west| local + west)
    }
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
