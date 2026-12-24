//! The virus check's settings (RC-130-63), shown on the page Programs. All protected: whoever switches
//! the check on or names another clamd sends the content of files there, and that is a person's
//! choice, never an agent's.
//!
//! Off as delivered, after an update too: until a person switches it on nothing is loaded, looked
//! for or contacted (`crate::scans`).

use super::{SettingKind, SettingPage, SettingSpec};

/// The virus check as a whole.
pub const SCAN_ENABLED_KEY: &str = "scan.enabled";
/// The largest file that is checked, in MiB: a file is in memory whole while it is.
pub const SCAN_MAX_FILE_KEY: &str = "scan.max_file_mib";
/// Where ClamAV's clamd listens; empty to look where its configuration says. Not used on Windows.
pub const SCAN_CLAMD_ADDRESS_KEY: &str = "scan.clamd_address";
/// Whether what was unpacked is checked (RC-130-66).
pub const SCAN_AFTER_EXTRACT_KEY: &str = "scan.after_extract";
/// Whether what was copied from a server is checked (RC-130-66).
pub const SCAN_AFTER_DOWNLOAD_KEY: &str = "scan.after_download";

/// The default of [`SCAN_MAX_FILE_KEY`].
pub const DEFAULT_SCAN_MAX_FILE_MIB: i64 = 100;
/// The most [`SCAN_MAX_FILE_KEY`] takes: 1 GiB.
const MAX_FILE_MIB: i64 = 1024;

pub(super) const ENABLED: SettingSpec = SettingSpec {
    key: SCAN_ENABLED_KEY,
    page: SettingPage::Programs,
    kind: SettingKind::Bool { default: false },
    label: "setting.scan.enabled",
    help: "setting.scan.enabled.help",
    protected: true,
    restart: false,
};

pub(super) const MAX_FILE: SettingSpec = SettingSpec {
    key: SCAN_MAX_FILE_KEY,
    page: SettingPage::Programs,
    kind: SettingKind::Int {
        min: 1,
        max: MAX_FILE_MIB,
        default: DEFAULT_SCAN_MAX_FILE_MIB,
    },
    label: "setting.scan.max_file_mib",
    help: "setting.scan.max_file_mib.help",
    protected: true,
    restart: false,
};

pub(super) const CLAMD_ADDRESS: SettingSpec = SettingSpec {
    key: SCAN_CLAMD_ADDRESS_KEY,
    page: SettingPage::Programs,
    kind: SettingKind::ScannerAddress { default: "" },
    label: "setting.scan.clamd_address",
    help: "setting.scan.clamd_address.help",
    protected: true,
    restart: false,
};

pub(super) const AFTER_EXTRACT: SettingSpec = SettingSpec {
    key: SCAN_AFTER_EXTRACT_KEY,
    page: SettingPage::Programs,
    kind: SettingKind::Bool { default: false },
    label: "setting.scan.after_extract",
    help: "setting.scan.after_extract.help",
    protected: true,
    restart: false,
};

pub(super) const AFTER_DOWNLOAD: SettingSpec = SettingSpec {
    key: SCAN_AFTER_DOWNLOAD_KEY,
    page: SettingPage::Programs,
    kind: SettingKind::Bool { default: false },
    label: "setting.scan.after_download",
    help: "setting.scan.after_download.help",
    protected: true,
    restart: false,
};

/// `text` as the address of this computer's clamd: a socket's absolute path, or a port of
/// `127.0.0.1` or `[::1]`; empty for none. `None` for anything else - another computer among it.
pub(super) fn address(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return Some(String::new());
    }
    #[cfg(unix)]
    let address = text
        .parse::<rc_scan::Address>()
        .ok()
        .map(|address| address.to_string());
    // Windows asks its own protection; an address would do nothing.
    #[cfg(not(unix))]
    let address: Option<String> = None;
    address.filter(|address| address.len() <= super::MAX_TEXT)
}

#[cfg(test)]
#[path = "scan_tests.rs"]
mod tests;
