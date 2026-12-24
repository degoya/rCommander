//! What every scanner offers: [`Scanner`], the [`Sample`] it takes and the [`Info`] about itself.

use std::{
    fmt,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::{Reason, Scanned};

/// Signatures older than this are worth a hint; the result of a check stays the same.
const OUTDATED: Duration = Duration::from_hours(7 * 24);

/// A virus scanner of this computer.
///
/// Making one touches nothing; only `info` and `scan` look for the scanner and talk to it. A
/// dropped future ends the waiting at once, even where the scanner itself cannot be stopped.
#[async_trait]
pub trait Scanner: Send + Sync {
    /// Looks for the scanner anew and asks what it is. `Err` where no check can begin, with the
    /// reason every file would have.
    async fn info(&self) -> Result<Info, Reason>;

    /// Asks about one content, which always goes to the scanner whole. A content over
    /// [`Info::limit`] is [`Reason::TooLarge`] and is not sent.
    async fn scan(&self, sample: Sample) -> Scanned;

    /// Lets go of what is held between two checks: a session, a context, what `info` found. For the
    /// end of a check and for switching the virus check off; the next call starts anew.
    async fn close(&self) {}
}

/// One content to ask about.
#[derive(Clone)]
pub struct Sample {
    /// The file's name alone, without folder or server: the scanner may keep it in its history. A
    /// scanner that needs no name gets none.
    pub name: String,
    /// The marked file or archive the content belongs to. The entries of one archive share a number
    /// and follow each other, so a scanner with sessions can ask about them in one.
    pub unit: u64,
    /// The whole content, shared so that asking again needs no second reading.
    pub bytes: Arc<Vec<u8>>,
}

/// The content stays out of logs and test failures.
impl fmt::Debug for Sample {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Sample")
            .field("name", &self.name)
            .field("unit", &self.unit)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

/// What a scanner says about itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Info {
    /// The scanner's name, as `ClamAV`.
    pub name: String,
    /// Its version, where it tells one.
    pub version: Option<String>,
    /// Its signatures, where it tells about them.
    pub signatures: Option<Signatures>,
    /// The largest content in bytes that is sent: the smallest of the setting and what is known of
    /// the scanner's own limits.
    pub limit: u64,
    /// The scanner may have left out parts of a content without saying so, because it stops at
    /// limits of its own and does not report it.
    pub silent_limits: bool,
}

/// The state of a scanner's signatures.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signatures {
    /// The number of the database, as the scanner writes it.
    pub number: String,
    /// When it was made, in seconds since 1970; `None` where the date could not be read.
    pub built: Option<i64>,
}

impl Signatures {
    /// Whether the signatures are more than seven days old at `now`. Unknown is not old.
    #[must_use]
    pub fn outdated(&self, now: SystemTime) -> bool {
        let Some(built) = self.built.and_then(|built| u64::try_from(built).ok()) else {
            return false;
        };
        now.duration_since(UNIX_EPOCH)
            .is_ok_and(|now| now.as_secs().saturating_sub(built) > OUTDATED.as_secs())
    }
}

#[cfg(test)]
#[path = "scanner_tests.rs"]
mod tests;
