//! What is known about a file after a check: [`Scanned`], and the [`Reason`] a check has none.

use serde::{Deserialize, Serialize};

/// The longest name of a finding kept, in characters. The name is a foreign text.
pub const MAX_FINDING: usize = 200;

/// The answer about one [`Sample`](crate::Sample).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scanned {
    /// The scanner looked and reported nothing. No promise that the file is harmless.
    Clear,
    /// The scanner reported something.
    Found {
        /// What the scanner calls it, made fit to show ([`Scanned::found`]); `None` where the
        /// scanner names nothing, as with AMSI.
        name: Option<String>,
        /// An administrator's rule blocked the content, not a detection.
        policy: bool,
    },
    /// Nobody knows: the content was not checked, or not wholly.
    Unchecked(Reason),
}

impl Scanned {
    /// A finding with the name the scanner gave. The name is a foreign text: characters that steer
    /// a terminal or turn the reading direction are replaced, and it ends at [`MAX_FINDING`]
    /// characters. An empty name is none.
    #[must_use]
    pub fn found(name: &str) -> Self {
        let name: String = name
            .trim()
            .chars()
            .take(MAX_FINDING)
            .map(|c| if steers(c) { '\u{fffd}' } else { c })
            .collect();
        Self::Found {
            name: (!name.is_empty()).then_some(name),
            policy: false,
        }
    }
}

/// Whether `c` changes how the text around it is shown instead of being shown itself.
fn steers(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

/// Why a content was not checked. The scanner gives the first ones, whoever reads the files the
/// others. The code ([`Reason::code`]) is fixed: reports, MCP answers and texts go by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// No scanner is set up, or none answers.
    NoScanner,
    /// The scanner's address is not to be trusted, or this user may not ask it. Nothing was sent.
    ScannerRefused,
    /// The scanner did not answer in time.
    ScannerTimeout,
    /// The scanner failed, or answered something that is no result.
    ScannerAnswer,
    /// The scanner stopped at a limit of its own and says so.
    ScannerLimit,
    /// Larger than the setting, the scanner or the limits for archives allow. Nothing was sent.
    TooLarge,
    /// So small that the scanner skips it.
    TooSmall,
    /// Encrypted, so the scanner could not look inside.
    Encrypted,
    /// An archive nobody could look into, so whether it holds encrypted files is not known.
    NotLookedInto,
    /// The file changed while it was read.
    Changed,
    /// The file was gone.
    Vanished,
    /// Another program holds the file.
    Locked,
    /// The file could not be read.
    Unreadable,
    /// A link; it is not followed.
    Link,
    /// A device, a pipe or a socket; it is never opened.
    NotAFile,
    /// The content is only in the cloud; it is not fetched.
    CloudOnly,
    /// A file kept from assistants.
    KeptFromAgents,
    /// The check was cancelled before this file.
    Cancelled,
    /// The virus check was switched off before this file.
    SwitchedOff,
}

impl Reason {
    /// Every reason, for the tests that go through all of them and for the texts.
    pub const ALL: [Self; 19] = [
        Self::NoScanner,
        Self::ScannerRefused,
        Self::ScannerTimeout,
        Self::ScannerAnswer,
        Self::ScannerLimit,
        Self::TooLarge,
        Self::TooSmall,
        Self::Encrypted,
        Self::NotLookedInto,
        Self::Changed,
        Self::Vanished,
        Self::Locked,
        Self::Unreadable,
        Self::Link,
        Self::NotAFile,
        Self::CloudOnly,
        Self::KeptFromAgents,
        Self::Cancelled,
        Self::SwitchedOff,
    ];

    /// The fixed code, as serde writes it.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::NoScanner => "no_scanner",
            Self::ScannerRefused => "scanner_refused",
            Self::ScannerTimeout => "scanner_timeout",
            Self::ScannerAnswer => "scanner_answer",
            Self::ScannerLimit => "scanner_limit",
            Self::TooLarge => "too_large",
            Self::TooSmall => "too_small",
            Self::Encrypted => "encrypted",
            Self::NotLookedInto => "not_looked_into",
            Self::Changed => "changed",
            Self::Vanished => "vanished",
            Self::Locked => "locked",
            Self::Unreadable => "unreadable",
            Self::Link => "link",
            Self::NotAFile => "not_a_file",
            Self::CloudOnly => "cloud_only",
            Self::KeptFromAgents => "kept_from_agents",
            Self::Cancelled => "cancelled",
            Self::SwitchedOff => "switched_off",
        }
    }
}

#[cfg(test)]
#[path = "verdict_tests.rs"]
mod tests;
