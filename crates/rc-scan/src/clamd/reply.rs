//! What clamd's answers mean.

use crate::{Reason, Scanned, Signatures};

/// The first word of a refused command (`EnableVersionCommand no` and its siblings).
const UNAVAILABLE: &str = "COMMAND UNAVAILABLE";

/// What `VERSION` told.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Version {
    /// `1.5.5`; `None` where clamd keeps it to itself.
    pub(super) engine: Option<String>,
    pub(super) signatures: Option<Signatures>,
}

impl Version {
    /// ClamAV 0.105 raised its default limits. The command `VERSION` can be switched off only in
    /// later ones, so an unknown version is a new one.
    pub(super) fn has_small_defaults(&self) -> bool {
        let Some(engine) = &self.engine else {
            return false;
        };
        let mut parts = engine
            .split(|c: char| !c.is_ascii_digit())
            .map(|part| part.parse::<u32>().unwrap_or(0));
        let major = parts.next().unwrap_or(0);
        let minor = parts.next().unwrap_or(0);
        (major, minor) < (0, 105)
    }
}

/// Reads `ClamAV 1.5.5/27780/Wed Oct  1 08:25:02 2026`, or `ClamAV 1.5.5` from a clamd without an
/// official database.
pub(super) fn version(reply: &str) -> Result<Version, Reason> {
    if reply.starts_with(UNAVAILABLE) {
        return Ok(Version::default());
    }
    let Some(rest) = reply.strip_prefix("ClamAV ") else {
        return Err(Reason::ScannerAnswer);
    };
    let mut parts = rest.splitn(3, '/');
    let engine = parts.next().map(shown).filter(|engine| !engine.is_empty());
    let number = parts.next().map(shown).filter(|number| !number.is_empty());
    let built = parts.next().and_then(seconds);
    Ok(Version {
        engine,
        signatures: number.map(|number| Signatures { number, built }),
    })
}

/// A short text of clamd's, letters and digits only.
fn shown(text: &str) -> String {
    text.trim()
        .chars()
        .filter(char::is_ascii_graphic)
        .take(40)
        .collect()
}

/// Seconds since 1970 of `Wed Oct  1 08:25:02 2026`, read as UTC: the day is what matters.
fn seconds(date: &str) -> Option<i64> {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let words: Vec<&str> = date.split_whitespace().collect();
    let [_, month, day, clock, year] = words[..] else {
        return None;
    };
    let month = i64::try_from(MONTHS.iter().position(|name| *name == month)?).ok()? + 1;
    let day = day
        .parse::<i64>()
        .ok()
        .filter(|day| (1..=31).contains(day))?;
    let year = year
        .parse::<i64>()
        .ok()
        .filter(|year| (1970..=9999).contains(year))?;
    let clock: Vec<i64> = clock
        .split(':')
        .map(|part| {
            part.parse::<i64>()
                .ok()
                .filter(|part| (0..=60).contains(part))
        })
        .collect::<Option<_>>()?;
    let [hour, minute, second] = clock[..] else {
        return None;
    };
    // Days since 1970 in the Gregorian calendar, the year beginning in March.
    let shifted = if month > 2 { year } else { year - 1 };
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = shifted * 365 + shifted / 4 - shifted / 100 + shifted / 400 + day_of_year - 719_468;
    Some(days * 86_400 + hour * 3600 + minute * 60 + second)
}

/// Reads the answer to `INSTREAM`. Only `stream: OK` is "no finding".
pub(super) fn scanned(reply: &str) -> Scanned {
    let Some(said) = reply.strip_prefix("stream: ") else {
        return Scanned::Unchecked(if reply.starts_with("INSTREAM size limit exceeded") {
            Reason::TooLarge
        } else {
            Reason::ScannerAnswer
        });
    };
    if said == "OK" {
        return Scanned::Clear;
    }
    let Some(name) = said.strip_suffix(" FOUND") else {
        return Scanned::Unchecked(Reason::ScannerAnswer);
    };
    if name.starts_with("Heuristics.Limits.Exceeded") {
        Scanned::Unchecked(Reason::ScannerLimit)
    } else if name.starts_with("Heuristics.Encrypted.") {
        Scanned::Unchecked(Reason::Encrypted)
    } else {
        Scanned::found(name)
    }
}

#[cfg(test)]
#[path = "reply_tests.rs"]
mod tests;
