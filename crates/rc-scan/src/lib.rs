//! Asks the virus scanner of this computer about bytes in memory (RC-130-60), and says honestly
//! what it knows: [`Scanned`] is a finding, no finding, or not checked with a [`Reason`]. Nothing
//! here calls a file harmless, and every failure on the way is "not checked", never "no finding".
//!
//! A leaf on purpose: no `rc-*` crate, so another program can take it as it is. It reads no file it
//! is asked about, writes none and starts no program; a caller hands over a [`Sample`] and gets an
//! answer from a [`Scanner`]. Making a scanner touches nothing: configuration, socket or library
//! are first looked for by [`Scanner::info`] or [`Scanner::scan`].
//!
//! `Clamd` asks ClamAV on Linux and macOS, `Amsi` the virus protection registered with Windows.

// The tests hold everything but the calls themselves on every system.
#[cfg(any(windows, test))]
mod amsi;
#[cfg(unix)]
mod clamd;
mod pattern;
mod scanner;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
mod verdict;

#[cfg(windows)]
pub use amsi::Amsi;
#[cfg(unix)]
pub use clamd::{Address, BadAddress, Clamd, DEFAULT_PORT};
pub use pattern::test_pattern;
pub use scanner::{Info, Sample, Scanner, Signatures};
pub use verdict::{MAX_FINDING, Reason, Scanned};
