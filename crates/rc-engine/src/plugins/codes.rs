//! The stable codes a viewer plugin's failure shows as in the window (`error.<code>`): the host's
//! own, and one for everything a plugin names itself, which is its text, not rCommander's.

use rc_plugin_host::codes;

/// A failure the plugin reported in its own words.
pub const PLUGIN_FAILED: &str = "plugin_failed";

/// The plugin whose tree a location names is not there: switched off, removed, never installed.
pub const PLUGIN_TREE_MISSING: &str = "plugin_tree_missing";

/// A folder of a plugin's tree lists more than rCommander takes.
pub const PLUGIN_LISTING_TOO_LARGE: &str = "plugin_listing_too_large";

/// A file of a plugin's tree was replaced while it was read (RC-130-09).
pub const PLUGIN_FILE_CHANGED: &str = "plugin_file_changed";

/// A connection's plugin is not installed (RC-130-09).
pub const PLUGIN_MISSING: &str = "plugin_missing";

/// A connection's plugin is switched off, or all plugins are.
pub const PLUGIN_DISABLED: &str = "plugin_disabled";

/// A connection's plugin is signed by another key than when it was set up.
pub const PLUGIN_KEY_CHANGED: &str = "plugin_key_changed";

/// Nobody allowed the plugin to reach the connection's address.
pub const PLUGIN_NOT_APPROVED: &str = "plugin_not_approved";

/// A location with the scheme of a connection plugin names no connection.
pub const PLUGIN_CONNECTION_NEEDED: &str = "plugin_connection_needed";

/// Every code a viewer plugin's failure shows as; each has its `error.<code>` text.
pub const ALL_CODES: &[&str] = &[
    PLUGIN_FAILED,
    codes::PLUGIN_CRASHED,
    codes::PLUGIN_TIMED_OUT,
    codes::PLUGIN_OUT_OF_FUEL,
    codes::PLUGIN_OUT_OF_MEMORY,
    codes::PLUGIN_DENIED,
    codes::PLUGIN_SUSPENDED,
    codes::PLUGIN_CANCELLED,
    codes::PLUGIN_BAD_OUTPUT,
    codes::PLUGIN_OUTPUT_TOO_LARGE,
    codes::PLUGIN_WRITE_TOO_LARGE,
    codes::PLUGIN_SINK_FAILED,
    codes::PLUGIN_SOURCE_FAILED,
    codes::PLUGIN_UNKNOWN_HANDLE,
    codes::PLUGIN_INVALID,
    codes::PLUGIN_SESSION_CLOSED,
    codes::PLUGIN_OUTPUT_NOT_OFFERED,
    codes::PLUGIN_REQUEST_TOO_LARGE,
    codes::PLUGIN_UNKNOWN_NODE,
    codes::PLUGIN_TREE_TOO_DEEP,
    codes::PLUGIN_HOST_FAILED,
    // An inventory's (RC-100-39).
    codes::PLUGIN_SECRET_MISSING,
    codes::PLUGIN_SECRET_TARGET_NOT_ALLOWED,
    codes::PLUGIN_CLOCK_WRONG,
    codes::PLUGIN_SIGN_REGION,
    codes::PLUGIN_INVENTORY_TOO_LARGE,
    // A compare plugin's (RC-100-41).
    codes::PLUGIN_COMPARE_TOO_LARGE,
    // A tree's of a file-system plugin (RC-120-41).
    PLUGIN_TREE_MISSING,
    PLUGIN_LISTING_TOO_LARGE,
    PLUGIN_FILE_CHANGED,
    // A plugin's connection that cannot be opened (RC-130-09).
    PLUGIN_MISSING,
    PLUGIN_DISABLED,
    PLUGIN_KEY_CHANGED,
    PLUGIN_NOT_APPROVED,
    PLUGIN_CONNECTION_NEEDED,
    codes::PLUGIN_FEATURE_MISSING,
    codes::PLUGIN_HTTP_DENIED,
    codes::PLUGIN_HTTP_FAILED,
    codes::PLUGIN_HTTP_TOO_LARGE,
    codes::PLUGIN_HTTP_TIME_BUDGET,
];

/// The code of a failure the host answered: its own code, or [`PLUGIN_FAILED`].
#[must_use]
pub fn failure_code(code: Option<&str>) -> &'static str {
    code.and_then(|code| ALL_CODES.iter().find(|known| **known == code).copied())
        .unwrap_or(PLUGIN_FAILED)
}

#[cfg(test)]
#[path = "codes_tests.rs"]
mod tests;
