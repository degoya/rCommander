//! What the `plugins.*` commands answer: each plugin with its versions, switch, health, key and
//! settings, and the preview of a package before it is installed. Field names stay clear of the
//! MCP mask's secret names (`key`, `token`, ...), since `plugins_list` answers with them.

use rc_db::{PluginExecution, PluginExecutionSummary};
use rc_plugin_host::{PackagePreview, Permissions};
use serde::{Deserialize, Serialize};

/// One installed plugin as the Plugins page and `plugins_list` show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    /// The plugin kind: `viewer`, `secrets`, `inventory`, `compare`, `packer`, `content`,
    /// `filesystem` or `connection`.
    pub kind: String,
    pub description: String,
    pub author: String,
    /// The version that runs; `None` when no version verifies.
    pub version: Option<String>,
    /// Switched on by the person (and the master switch on).
    pub enabled: bool,
    /// Suspended after repeated failures until the person resumes it.
    pub suspended: bool,
    /// It came with rCommander.
    pub bundled: bool,
    /// `false` for a package development mode accepted unsigned.
    pub signed: bool,
    /// Why no version verifies, when none does: the newest version's refusal code, such as
    /// `plugin_key_untrusted` for a package signed by a key this build does not trust (RC-100-79).
    #[serde(default)]
    pub refused: Option<String>,
    /// The signing key's id and fingerprint.
    pub key_id: String,
    pub key_fingerprint: Option<String>,
    /// The signing key is one a person confirmed and has not revoked - not a compiled-in root:
    /// `plugins.revoke_key` takes it back (RC-120-25).
    #[serde(default)]
    pub key_confirmed: bool,
    pub permissions: Permissions,
    /// What a packer reads and writes (`[packer]`, RC-120-40); `None` for every other kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub packer: Option<PackerInfo>,
    /// The tree of a file-system or connection plugin (`[filesystem]`, RC-120-41); `None` for
    /// every other kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filesystem: Option<FilesystemInfo>,
    /// Every installed version, newest first.
    pub versions: Vec<VersionInfo>,
    /// The plugin's own settings, `plugin.<id>.<name>`.
    pub settings: Vec<PluginSettingInfo>,
}

/// What a packer's manifest says of its format; which files it claims is in
/// [`Permissions::extensions`] and its neighbours.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackerInfo {
    /// The format's name, such as `cpio`; never one rCommander has built in.
    pub format: String,
    /// What the plugin does beyond listing, extracting and testing: `pack`, `modify`, `delete`.
    /// Declared by the plugin; the pack and update jobs ask it for nothing else (RC-120-40).
    pub features: Vec<String>,
}

/// What the manifest of a file-system or connection plugin says of its tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilesystemInfo {
    /// What the tree's locations start with: `<scheme>:///<path>`, a connection's
    /// `<scheme>://<connection>/<path>`.
    pub scheme: String,
    /// What the tree does beyond listing and reading, by the manifest's names: `write`, `append`,
    /// `rename`, `rename_folders`, `mkdir`, `delete`, `set_mtime`, `set_attributes`,
    /// `free_space`, `whole_writes`. Nothing else is ever asked of it.
    pub features: Vec<String>,
}

/// One installed version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionInfo {
    pub version: String,
    /// `active` (it runs), `previous` (a rollback's target), `staged`, `pending` (it runs from
    /// the next start) or `refused` (it does not verify).
    pub state: String,
    /// Why a refused version does not verify: a stable code.
    pub refused: Option<String>,
    pub bundled: bool,
    pub signed: bool,
    /// An open viewer holds it: it cannot be removed now.
    pub in_use: bool,
}

/// One of a plugin's own settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginSettingInfo {
    /// The rCommander setting: `plugin.<id>.<name>`.
    pub setting: String,
    /// The name the manifest declares.
    pub name: String,
    /// The plugin's text `<id>.setting.<name>` in the person's language, else `name`.
    pub label: String,
    /// `choice` or `text`.
    #[serde(rename = "type")]
    pub kind: String,
    /// A choice's values.
    pub values: Vec<String>,
    pub multiline: bool,
    pub default: Option<String>,
    /// A secret such as an access token: hidden on the page, `[redacted]` over MCP (RC-100-36).
    #[serde(default)]
    pub masked: bool,
    /// The stored value; `None` while the default applies.
    pub value: Option<String>,
}

/// The answer of a `plugins.*` command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum PluginsOutcome {
    /// `plugins.list`: every plugin by name, or the one asked for with the summary of its calls
    /// and the latest of them (RC-100-75).
    List {
        plugins: Vec<PluginInfo>,
        /// The latest calls, newest first: at most `calls_shown`.
        executions: Vec<PluginExecution>,
        /// What every retained call adds up to; only with an id.
        #[serde(default)]
        summary: Option<PluginExecutionSummary>,
        /// `plugins.recent_calls_shown`: 0 hides the list of calls.
        #[serde(default)]
        calls_shown: u32,
        /// The master switch and development mode.
        plugins_enabled: bool,
        development_mode: bool,
    },
    /// `plugins.preview`: what the package is, before anything is installed.
    Preview {
        path: String,
        /// The lower-case hex SHA-256 of the file this preview read: `plugins.install` names it,
        /// and a file that changed since is refused (`plugin_package_changed`).
        digest: String,
        preview: PackagePreview,
        /// Whether confirming can install it.
        installable: bool,
        /// The versions of this plugin installed already.
        installed_versions: Vec<String>,
        /// What it may do or reach beyond the version that runs: capabilities as
        /// [`Permissions`] names them, claimed files after [`super::ADDED_FILE`] or
        /// [`super::ADDED_MAGIC`], secrets it fills in itself after [`super::ADDED_SENT`],
        /// [`rc_plugin_host::RIGHTS`], and another kind as
        /// [`super::ADDED_KIND`] with its name.
        added_permissions: Vec<String>,
        /// The tree of a file-system or connection plugin; `None` for every other kind.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        filesystem: Option<FilesystemInfo>,
    },
    /// `plugins.install`: installed; a first install runs at once, an update from the next
    /// start.
    Installed {
        plugin: PluginInfo,
        version: String,
        runs_now: bool,
    },
    /// The plugin after `plugins.enable`, `.disable`, `.rollback` or `.resume`.
    Changed { plugin: PluginInfo },
    /// `plugins.remove`: the version removed.
    Removed { id: String, version: String },
    /// `plugins.remove_old` without versions (RC-110-55): what it would remove, and the old
    /// versions an open viewer holds, which it leaves.
    OldVersions {
        versions: Vec<OldVersion>,
        held: Vec<OldVersion>,
    },
    /// `plugins.remove_old` with the versions the person confirmed: those removed, and those an
    /// open viewer held, left.
    OldRemoved {
        removed: Vec<OldVersion>,
        skipped: Vec<OldVersion>,
    },
    /// `plugins.answer` (RC-120-41): the question answered; never the answer.
    Answered { question: u64 },
    /// `plugins.revoke_key` (RC-120-25): the key with this fingerprint is revoked; `revoked` is
    /// `false` when it was revoked already.
    KeyRevoked { fingerprint: String, revoked: bool },
    /// `plugins.revoke_digest` (RC-120-25): the version is withdrawn by its content digest;
    /// `revoked` is `false` when it was withdrawn already.
    DigestRevoked {
        id: String,
        version: String,
        digest: String,
        revoked: bool,
    },
}

/// One old version `plugins.remove_old` names (RC-110-55).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OldVersion {
    pub id: String,
    /// The plugin's name; what its manifest claims when the version does not verify.
    pub name: String,
    pub version: String,
    pub reason: OldReason,
    /// Why it does not verify, for [`OldReason::Refused`]: a stable code.
    #[serde(default)]
    pub refused: Option<String>,
}

/// Why a version is old.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OldReason {
    /// It verifies, but another version runs.
    Inactive,
    /// It does not verify.
    Refused,
}

/// A version of a plugin, as `plugins.remove_old` takes the confirmed ones.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginVersionRef {
    pub id: String,
    pub version: String,
}
