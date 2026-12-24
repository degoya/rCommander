//! Another package made from a test package: a further version, or other grants.

use std::io::Cursor;

use ed25519_dalek::SigningKey;

use crate::{package::read_archive, package_plugin};

/// `package` with `edit` applied to the text of its manifest, signed by `key` anew.
///
/// # Panics
///
/// `package` is none, or the packager refuses the edited one, which a test helper may.
#[must_use]
pub fn repackaged(package: &[u8], key: &SigningKey, edit: impl Fn(&str) -> String) -> Vec<u8> {
    let (manifest, component, _, locales) =
        read_archive(Cursor::new(package)).expect("a test package");
    let manifest = edit(std::str::from_utf8(&manifest).expect("a manifest in UTF-8"));
    package_plugin(manifest.as_bytes(), &component, &locales, Some(key))
        .expect("a valid test package")
}
