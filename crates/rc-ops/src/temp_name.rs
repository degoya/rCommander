//! The names rCommander gives a file beside its target for a while, in one place (RC-080-48): a
//! copy's part file `<name>.rcpart`, a packed archive's and a copy through the operating
//! system's (RC-110-65) `.<name>.<job>.rcpart`, a case-only
//! rename's `.rc-tmp-<process>-<time>-<n>`, the compare window's save `.rc-tmp-<process>-<time>-save`
//! (RC-100-94), a move's look whether two folders are one `rc-<process>-<random>.rcpart`
//! (RC-120-87; `rc_checksum` tries a folder with the same kind of name before it hashes) and a
//! multi-rename's `.rc-rename-<tag>-<n>` - the last
//! made by `rc_rename`, which this crate builds on, from its [`rc_rename::TEMP_PREFIX`].
//! [`is_temp_name`] knows every one of them, for whatever sweeps or hides what a run left. A
//! part or packing name that would pass 255 bytes is shortened (RC-120-12).

use std::{
    collections::hash_map::RandomState,
    ffi::{OsStr, OsString},
    hash::BuildHasher as _,
    path::{Path, PathBuf},
};

/// What a part file adds to its target's name.
pub(crate) const PART_SUFFIX: &str = ".rcpart";

/// How a case-only rename's temporary name starts.
pub(crate) const CASE_PREFIX: &str = ".rc-tmp-";

/// The longest file name a temporary name may have: 255 bytes, what Linux, macOS and the
/// servers take; NTFS counts 255 UTF-16 units, which 255 bytes of UTF-8 never exceed.
const NAME_MAX: usize = 255;

/// How many hex digits of the name's hash a shortened temporary name carries.
const HASH_DIGITS: usize = 12;

/// The part file of `dest`: `<name>.rcpart` beside it, shortened where that is too long.
pub(crate) fn part_path(dest: &Path) -> PathBuf {
    dest.with_file_name(fitted(
        "",
        dest.file_name().unwrap_or_default(),
        PART_SUFFIX,
    ))
}

/// The temporary file the archive `dest` of job `job` is written to: beside it, hidden.
pub(crate) fn pack_path(dest: &Path, job: u64) -> PathBuf {
    let suffix = format!(".{job}{PART_SUFFIX}");
    dest.with_file_name(fitted(".", dest.file_name().unwrap_or_default(), &suffix))
}

/// The number of the job under which [`pack_path`] gives the archive `dest` the temporary file
/// `name`; `None` when it is no such file. An update or a pack of `dest` in an earlier run -
/// another process, whose job numbers began at 1 again - may have left it (RC-110-05), or a job
/// still at work writes it.
pub(crate) fn pack_job(dest: &Path, name: &OsStr) -> Option<u64> {
    let stem = name
        .as_encoded_bytes()
        .strip_suffix(PART_SUFFIX.as_bytes())?;
    let dot = stem.iter().rposition(|byte| *byte == b'.')?;
    let digits = std::str::from_utf8(stem.get(dot + 1..)?).ok()?;
    let job = digits.parse::<u64>().ok()?;
    (pack_path(dest, job).file_name() == Some(name)).then_some(job)
}

/// `prefix`, `name` and `suffix` as one file name of at most [`NAME_MAX`] bytes (RC-120-12). A
/// name that fits stays as it is, so a part file an older version left is still found; a longer
/// one keeps the start of `name`, cut between two characters, and `~` with a hash of the whole
/// name in place of the rest, so two long names with the same start get two temporary names.
fn fitted(prefix: &str, name: &OsStr, suffix: &str) -> OsString {
    if prefix.len() + name.len() + suffix.len() <= NAME_MAX {
        let mut whole = OsString::from(prefix);
        whole.push(name);
        whole.push(suffix);
        return whole;
    }
    let hash = blake3::hash(name.as_encoded_bytes()).to_hex();
    let hash = hash.get(..HASH_DIGITS).unwrap_or_default();
    let room = NAME_MAX.saturating_sub(prefix.len() + 1 + HASH_DIGITS + suffix.len());
    let lossy = name.to_string_lossy();
    let start = lossy
        .get(..lossy.floor_char_boundary(room))
        .unwrap_or_default();
    OsString::from(format!("{prefix}{start}~{hash}{suffix}"))
}

/// The file a copy through the operating system's own call (RC-110-65) is written to before it
/// takes `dest`'s name: hidden beside it, as [`pack_path`] - never `<name>.rcpart`, which a
/// restart continues, while a system copy broken off may hold its whole length with only a part
/// of it written (`CopyFileExW` sets the size first).
pub(crate) fn system_copy_path(dest: &Path, job: u64) -> PathBuf {
    pack_path(dest, job)
}

/// The `n`-th candidate in `dir` for a case-only rename's temporary name, `nanos` the run's
/// time: `.rc-tmp-<process>-<time>-<n>`.
pub(crate) fn case_path(dir: &Path, nanos: u32, n: u32) -> PathBuf {
    dir.join(format!(
        "{CASE_PREFIX}{:x}-{nanos:x}-{n}",
        std::process::id()
    ))
}

/// The temporary file a save of `dest` writes before it takes `dest`'s place (the compare
/// window's edit mode, RC-100-94), `nanos` the save's time: `.rc-tmp-<process>-<time>-save`
/// beside it.
#[must_use]
pub fn save_path(dest: &Path, nanos: u32) -> PathBuf {
    dest.with_file_name(format!(
        "{CASE_PREFIX}{:x}-{nanos:x}-save",
        std::process::id()
    ))
}

/// A name no other file has, for the empty file a move looks for in two folders
/// (`same_place.rs`): plain, without a leading dot, which some servers refuse or hide.
pub(crate) fn probe_name() -> String {
    // Each `RandomState` hashes with keys of its own: random without a crate for it.
    let random = RandomState::new().hash_one(std::process::id());
    format!("rc-{:x}-{random:016x}{PART_SUFFIX}", std::process::id())
}

/// Whether the file name `name` is one of rCommander's temporary names.
#[must_use]
pub fn is_temp_name(name: &str) -> bool {
    name.ends_with(PART_SUFFIX)
        || name.starts_with(CASE_PREFIX)
        || name.starts_with(rc_rename::TEMP_PREFIX)
}

#[cfg(test)]
#[path = "temp_name_tests.rs"]
mod tests;
