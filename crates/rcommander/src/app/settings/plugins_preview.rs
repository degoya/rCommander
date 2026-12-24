//! What the preview of a package says in words: where its signing key stands, the rights the
//! package has, and apart from them the ones that are new against the installed version
//! (RC-130-16).

use rc_engine::{
    ADDED_FILE, ADDED_KIND, ADDED_MAGIC, ADDED_SENT, KeyStatus, PackagePreview, Permissions,
};

use super::plugins::Preview;
use crate::i18n::t;

/// Where the signing key stands; for a key trusted under another id both ids (RC-130-15).
pub fn key(preview: &PackagePreview) -> String {
    match preview.key {
        KeyStatus::Trusted => t!("settings.plugins.key_trusted"),
        KeyStatus::Untrusted => t!("settings.plugins.key_untrusted"),
        KeyStatus::Mismatch => t!("settings.plugins.key_mismatch"),
        KeyStatus::Revoked => t!("settings.plugins.key_revoked"),
        KeyStatus::Unsigned => t!("settings.plugins.key_unsigned"),
        KeyStatus::Changed => t!("settings.plugins.key_changed"),
        KeyStatus::OtherId => {
            return t!(
                "settings.plugins.key_other_id",
                known = preview.known_key_id.as_deref().unwrap_or_default(),
                named = preview.key_id
            );
        }
    }
    .to_owned()
}

/// The capabilities the package asks for, new or not; `None` when it asks for none.
pub fn rights(shown: &Preview) -> Option<String> {
    let rights = &shown.preview.permissions.capabilities;
    (!rights.is_empty()).then(|| t!("settings.plugins.rights", permissions = rights.join(", ")))
}

/// What the package may do besides, new or not, a sentence each. A tree's rights are among the
/// lines of `plugins_tree.rs`.
pub fn does(shown: &Preview) -> Vec<String> {
    let rights = &shown.preview.permissions.rights;
    rights
        .iter()
        .filter(|right| shown.filesystem.is_none() || !right.starts_with("tree_"))
        .map(|right| in_words(right))
        .collect()
}

/// Every file the package claims: extensions, the claimed file names (RC-100-80) and leading bytes.
pub fn files(permissions: &Permissions) -> String {
    let magics = permissions.magic_patterns.iter().map(|magic| bytes(magic));
    permissions
        .extensions
        .iter()
        .chain(&permissions.names)
        .cloned()
        .chain(magics)
        .collect::<Vec<_>>()
        .join(", ")
}

/// A leading-byte pattern, `<offset> <hex>`, in words.
fn bytes(magic: &str) -> String {
    let (offset, hex) = magic.split_once(' ').unwrap_or(("0", magic));
    t!("settings.plugins.magic", hex = hex, offset = offset)
}

/// What the package may do or reach beyond the installed version, in the words of the lines above,
/// the newly claimed files in one sentence; `None` for a first installation and for a version that
/// adds nothing.
pub fn added(shown: &Preview) -> Option<String> {
    let mut files = Vec::new();
    let mut added = Vec::new();
    for permission in &shown.added_permissions {
        if let Some(file) = permission.strip_prefix(ADDED_FILE) {
            files.push(file.to_owned());
        } else if let Some(magic) = permission.strip_prefix(ADDED_MAGIC) {
            files.push(bytes(magic));
        } else {
            added.push(in_words(permission));
        }
    }
    if !files.is_empty() {
        added.push(t!(
            "settings.plugins.more_files",
            claimed = files.join(", ")
        ));
    }
    (!added.is_empty()).then(|| t!("settings.plugins.added", permissions = added.join("; ")))
}

/// A right in the preview's own words; a capability stays as the manifest's grant names it.
fn in_words(permission: &str) -> String {
    if let Some(kind) = permission.strip_prefix(ADDED_KIND) {
        return t!("settings.plugins.other_kind", kind = kind);
    }
    if let Some(slots) = permission.strip_prefix(ADDED_SENT) {
        return t!("settings.plugins.sends_secrets", slots = slots);
    }
    match permission {
        "tree_write" => t!("settings.plugins.tree_writes"),
        "tree_mkdir" => t!("settings.plugins.tree_makes_folders"),
        "tree_rename" => t!("settings.plugins.tree_renames"),
        "tree_delete" => t!("settings.plugins.tree_deletes"),
        "tree_times" => t!("settings.plugins.tree_sets_times"),
        "pack_create" => t!("settings.plugins.pack_creates"),
        "pack_modify" => t!("settings.plugins.pack_modifies"),
        "pack_delete" => t!("settings.plugins.pack_deletes"),
        "lends_secrets" => t!("settings.plugins.lends_secrets"),
        "told_server" => t!("settings.plugins.told_server"),
        capability => capability,
    }
    .to_owned()
}

#[cfg(test)]
#[path = "plugins_preview_tests.rs"]
mod tests;
