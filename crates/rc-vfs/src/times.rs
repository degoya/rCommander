//! The time stamps archives and devices hand out (RC-120-32), turned into points in time once:
//! a date and time of this machine's local time (UnRAR's listing, a portable device's dates, a
//! zip member's DOS stamp) and a Windows FILETIME (7z, a zip member's NTFS field). `rc-ops`
//! reads an archive it updates through the same functions.

use std::time::{Duration, SystemTime};

use jiff::{
    civil::DateTime,
    tz::{AmbiguousOffset, TimeZone},
};

/// A date and time of this machine's local time as a point in time: the earlier of two when the
/// clock went back, none when it skipped the hour.
#[must_use]
pub fn local_civil_time(local: DateTime) -> Option<SystemTime> {
    let ambiguous = TimeZone::system().to_ambiguous_timestamp(local);
    match ambiguous.offset() {
        AmbiguousOffset::Gap { .. } => None,
        _ => ambiguous
            .earlier()
            .ok()
            .and_then(|time| SystemTime::try_from(time).ok()),
    }
}

/// A zip member's DOS date and time, as local time ([`local_civil_time`]).
#[must_use]
pub fn dos_time(stamp: zip::DateTime) -> Option<SystemTime> {
    let local = DateTime::new(
        i16::try_from(stamp.year()).ok()?,
        i8::try_from(stamp.month()).ok()?,
        i8::try_from(stamp.day()).ok()?,
        i8::try_from(stamp.hour()).ok()?,
        i8::try_from(stamp.minute()).ok()?,
        i8::try_from(stamp.second()).ok()?,
        0,
    )
    .ok()?;
    local_civil_time(local)
}

/// A Windows FILETIME (100 ns since 1601) as a time; `None` for 0, which means unset.
#[must_use]
pub fn file_time(ticks: u64) -> Option<SystemTime> {
    const TICKS_PER_SECOND: u64 = 10_000_000;
    const SECONDS_1601_TO_1970: u64 = 11_644_473_600;
    if ticks == 0 {
        return None;
    }
    let seconds = ticks / TICKS_PER_SECOND;
    // Below 10^7, times 100: below 10^9, so it fits.
    let nanos = u32::try_from((ticks % TICKS_PER_SECOND) * 100).ok()?;
    match seconds.checked_sub(SECONDS_1601_TO_1970) {
        Some(after) => SystemTime::UNIX_EPOCH.checked_add(Duration::new(after, nanos)),
        None => SystemTime::UNIX_EPOCH
            .checked_sub(Duration::from_secs(SECONDS_1601_TO_1970 - seconds))
            .and_then(|time| time.checked_add(Duration::from_nanos(u64::from(nanos)))),
    }
}
