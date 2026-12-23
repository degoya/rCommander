//! The two date formats a signed request needs: the basic ISO 8601 time AWS signs with, and the
//! `Date` header an answer carries, read to tell a wrong clock from a refused key.

use std::time::{SystemTime, UNIX_EPOCH};

const SECONDS_PER_DAY: u64 = 86_400;
/// Days from 0000-03-01 to 1970-01-01, where the calendar arithmetic below starts.
const EPOCH_DAYS: u64 = 719_468;
const DAYS_PER_ERA: u64 = 146_097;
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// A moment in seconds since 1970, UTC.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Timestamp(pub(super) u64);

impl Timestamp {
    pub(super) fn now() -> Self {
        Self(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|elapsed| elapsed.as_secs())
                .unwrap_or_default(),
        )
    }

    /// `20130524`: the day of a credential scope.
    pub(super) fn day(self) -> String {
        let (year, month, day) = civil(self.0 / SECONDS_PER_DAY);
        format!("{year:04}{month:02}{day:02}")
    }

    /// `20130524T000000Z`: the value of `x-amz-date`.
    pub(super) fn amz(self) -> String {
        let seconds = self.0 % SECONDS_PER_DAY;
        format!(
            "{}T{:02}{:02}{:02}Z",
            self.day(),
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    }

    /// A `Date` header's value (`Fri, 24 May 2013 00:00:00 GMT`), the one form HTTP servers send;
    /// `None` for anything else.
    pub(super) fn from_http_date(text: &str) -> Option<Self> {
        let (_, rest) = text.trim().split_once(", ")?;
        let mut parts = rest.split(' ');
        let day = number(parts.next()?, 1..=31)?;
        let name = parts.next()?;
        let month = MONTHS.iter().position(|month| *month == name)? as u64 + 1;
        let year = number(parts.next()?, 1970..=9999)?;
        let mut time = parts.next()?.split(':');
        let hour = number(time.next()?, 0..=23)?;
        let minute = number(time.next()?, 0..=59)?;
        let second = number(time.next()?, 0..=60)?;
        if parts.next() != Some("GMT") || parts.next().is_some() || time.next().is_some() {
            return None;
        }
        let days = days(year, month, day)?;
        Some(Self(
            days * SECONDS_PER_DAY + hour * 3600 + minute * 60 + second,
        ))
    }

    /// The seconds between two moments, whichever is later.
    pub(super) fn apart(self, other: Self) -> u64 {
        self.0.abs_diff(other.0)
    }
}

fn number(text: &str, range: std::ops::RangeInclusive<u64>) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok().filter(|value| range.contains(value))
}

/// The year, month and day of a day since 1970 (proleptic Gregorian, years starting in March so a
/// leap day is the last one).
fn civil(days: u64) -> (u64, u64, u64) {
    let shifted = days + EPOCH_DAYS;
    let era = shifted / DAYS_PER_ERA;
    let day_of_era = shifted % DAYS_PER_ERA;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let march_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * march_month + 2) / 5 + 1;
    let month = if march_month < 10 {
        march_month + 3
    } else {
        march_month - 9
    };
    let year = era * 400 + year_of_era + u64::from(month <= 2);
    (year, month, day)
}

/// The reverse of [`civil`]; `None` before 1970.
fn days(year: u64, month: u64, day: u64) -> Option<u64> {
    let year = year - u64::from(month <= 2);
    let year_of_era = year % 400;
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    (year / 400 * DAYS_PER_ERA + day_of_era).checked_sub(EPOCH_DAYS)
}

#[cfg(test)]
#[path = "clock_tests.rs"]
mod tests;
