//! A day of local time as the Unix seconds a search compares with (RC-130-75): "modified from" is
//! the day's first second, "to" its last. The find-files window reads its two date fields here, and
//! a saved search keeps the days themselves, so a day stays that day in another time zone.

use jiff::{
    Timestamp,
    civil::Date,
    tz::{AmbiguousOffset, TimeZone},
};

/// `text` as a day: `YYYY-MM-DD`.
pub(super) fn read_day(text: &str) -> Option<Date> {
    Date::strptime("%Y-%m-%d", text.trim()).ok()
}

/// The first second of `day` (`YYYY-MM-DD`) in local time; `None` for a text that is no day, a
/// midnight the clock skipped and a day before 1970.
#[must_use]
pub fn day_first_second(day: &str) -> Option<u64> {
    midnight(read_day(day)?)
}

/// The last second of `day` in local time; `None` as [`day_first_second`] has it.
#[must_use]
pub fn day_last_second(day: &str) -> Option<u64> {
    midnight(read_day(day)?.tomorrow().ok()?)?.checked_sub(1)
}

/// The day of local time whose first second is `seconds`; `None` when it lies within a day.
#[must_use]
pub fn day_beginning_at(seconds: u64) -> Option<String> {
    let day = local_day(seconds)?;
    (day_first_second(&day) == Some(seconds)).then_some(day)
}

/// The day of local time whose last second is `seconds`; `None` when it lies within a day.
#[must_use]
pub fn day_ending_at(seconds: u64) -> Option<String> {
    let day = local_day(seconds)?;
    (day_last_second(&day) == Some(seconds)).then_some(day)
}

fn local_day(seconds: u64) -> Option<String> {
    let at = Timestamp::from_second(i64::try_from(seconds).ok()?).ok()?;
    Some(TimeZone::system().to_datetime(at).date().to_string())
}

/// Local midnight of `day`: the earlier of two when the clock went back.
fn midnight(day: Date) -> Option<u64> {
    let ambiguous = TimeZone::system().to_ambiguous_timestamp(day.at(0, 0, 0, 0));
    if matches!(ambiguous.offset(), AmbiguousOffset::Gap { .. }) {
        return None;
    }
    u64::try_from(ambiguous.earlier().ok()?.as_second()).ok()
}

#[cfg(test)]
#[path = "days_tests.rs"]
mod tests;
