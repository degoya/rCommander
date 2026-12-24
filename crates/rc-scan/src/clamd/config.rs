//! The lines of `clamd.conf` that say where clamd listens and what it leaves unchecked. The
//! protocol tells nobody, so a limit that is not known here would end as a false "no finding".

use std::path::{Path, PathBuf};

use tokio::io::AsyncReadExt;

use super::UNKNOWN_LIMIT;

/// A configuration longer than this is none.
const MAX_CONFIG: u64 = 1024 * 1024;
const MIB: u64 = 1024 * 1024;

/// What a `clamd.conf` says; `None` where it is silent and clamd's default holds.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Config {
    pub(super) socket: Option<PathBuf>,
    pub(super) port: Option<u16>,
    /// `AlertExceedsMax`: clamd reports a content it did not check whole.
    pub(super) reports_limits: bool,
    stream: Option<u64>,
    file: Option<u64>,
    scan: Option<u64>,
}

impl Config {
    /// The largest content clamd takes and checks whole. `small_defaults`: a ClamAV before 0.105,
    /// whose defaults were a quarter of today's.
    pub(super) fn limit(&self, small_defaults: bool) -> u64 {
        let (file, scan) = if small_defaults {
            (UNKNOWN_LIMIT, 100 * MIB)
        } else {
            (100 * MIB, 400 * MIB)
        };
        // 0 switches the limits of the engine off; of the stream it leaves nothing.
        let engine = |value: Option<u64>, default| match value {
            Some(0) => u64::MAX,
            Some(value) => value,
            None => default,
        };
        self.stream
            .unwrap_or(file)
            .min(engine(self.file, file))
            .min(engine(self.scan, scan))
    }
}

/// The configuration at `path`; `None` where there is none, it may not be read or it is not
/// understood.
pub(super) async fn read(path: &Path) -> Option<Config> {
    let file = tokio::fs::File::open(path).await.ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_CONFIG + 1)
        .read_to_end(&mut bytes)
        .await
        .ok()?;
    if bytes.len() as u64 > MAX_CONFIG {
        return None;
    }
    parse(&String::from_utf8_lossy(&bytes))
}

/// `None` where a line that matters is not understood: better no limits known than wrong ones.
fn parse(text: &str) -> Option<Config> {
    let mut config = Config::default();
    let mut reports = None;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let value = value.trim();
        // A comment may follow a number or a yes, not a path.
        let word = value.split_whitespace().next().unwrap_or("");
        match key {
            // The untouched example, which clamd refuses.
            "Example" => return None,
            "LocalSocket" => {
                let path = value.trim_matches('"');
                if config.socket.is_none() && path.starts_with('/') {
                    config.socket = Some(PathBuf::from(path));
                }
            }
            "TCPSocket" => config.port = config.port.or(Some(word.parse().ok()?)),
            "StreamMaxLength" => smallest(&mut config.stream, size(word)?),
            "MaxFileSize" => smallest(&mut config.file, size(word)?),
            "MaxScanSize" => smallest(&mut config.scan, size(word)?),
            "AlertExceedsMax" => {
                let yes = ["yes", "true", "1"]
                    .iter()
                    .any(|yes| word.eq_ignore_ascii_case(yes));
                reports = Some(yes && reports.unwrap_or(true));
            }
            _ => {}
        }
    }
    config.reports_limits = reports.unwrap_or(false);
    Some(config)
}

/// Of a line written twice the stricter one: which of them clamd takes is its affair. 0 is "no
/// limit" and gives way.
fn smallest(limit: &mut Option<u64>, value: u64) {
    *limit = Some(match *limit {
        Some(old) if old != 0 && (value == 0 || old < value) => old,
        _ => value,
    });
}

/// A size as clamd reads it: digits, then `K`, `M`, `G` or nothing.
fn size(text: &str) -> Option<u64> {
    let digits = text.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let factor = match &text[digits.len()..] {
        "" => 1,
        "K" | "k" => 1024,
        "M" | "m" => MIB,
        "G" | "g" => 1024 * MIB,
        _ => return None,
    };
    digits.parse::<u64>().ok()?.checked_mul(factor)
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
