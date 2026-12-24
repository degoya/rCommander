//! Packages for tests: a working viewer component, one importing what no viewer is granted, and
//! signed or unsigned `.rcplug` packages of them - for this crate's tests and, through the
//! `test-support` feature, those of `rc-engine` and `rcommander`. Never in a shipped build.

mod repack;

use ed25519_dalek::SigningKey;

pub use repack::repackaged;

use crate::{package_plugin, public_key_base64, testbed};

/// A viewer that works: `open` offers `text`, `text` writes `hello`.
#[must_use]
pub fn viewer_component() -> Vec<u8> {
    testbed::Testbed::new().build()
}

/// The same viewer built against the current contract, for a manifest naming it - the SDK's
/// scaffold says the current `api_version`, the bundled plugins one before it at most.
#[must_use]
pub fn current_viewer_component() -> Vec<u8> {
    testbed::Testbed::new()
        .contract(rc_plugin_api::API_VERSION)
        .build()
}

/// A secret source built against the current contract that answers without a service: ready,
/// no entries, a fixed value (RC-100-33) - standing in for the SDK's `secrets` scaffold.
#[must_use]
pub fn current_secrets_component() -> Vec<u8> {
    testbed::secrets::SecretsBed::new().build()
}

/// An inventory built against the current contract that answers no host (RC-100-39) - standing
/// in for the SDK's `inventory` scaffold.
#[must_use]
pub fn current_inventory_component() -> Vec<u8> {
    testbed::inventory::InventoryBed::new().build()
}

/// A compare plugin built against the current contract that finds no change (RC-100-41) -
/// standing in for the SDK's `compare` scaffold.
#[must_use]
pub fn current_compare_component() -> Vec<u8> {
    testbed::compare::CompareBed::new().build()
}

/// A packer built against the current contract whose archives are empty (RC-120-40) - standing
/// in for the SDK's `packer` scaffold.
#[must_use]
pub fn current_packer_component() -> Vec<u8> {
    testbed::packer::PackerBed::new().build()
}

/// A content plugin built against the current contract with one field without a value
/// (RC-120-42) - standing in for the SDK's `content` scaffold.
#[must_use]
pub fn current_content_component() -> Vec<u8> {
    testbed::content::ContentBed::new().build()
}

/// A file system built against the current contract with an empty root (RC-120-41) - standing in
/// for the SDK's `filesystem` scaffold.
#[must_use]
pub fn current_filesystem_component() -> Vec<u8> {
    testbed::filesystem::FilesystemBed::new().build()
}

/// A connection plugin built against the current contract with an empty root (RC-130-09) - standing
/// in for the SDK's `connection` scaffold.
#[must_use]
pub fn current_connection_component() -> Vec<u8> {
    testbed::filesystem::FilesystemBed::connection().build()
}

/// A component importing `http`, which no viewer is granted.
#[must_use]
pub fn component_importing_http() -> Vec<u8> {
    testbed::importing_http()
}

/// A signing key from a fixed seed: the same key in every run.
#[must_use]
pub fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

/// A valid viewer manifest of plugin `id` (a lower-case UUIDv7) at `version`, signed by `key`
/// under `key_id`, claiming `.csv` and `.tsv`.
#[must_use]
pub fn viewer_manifest(id: &str, version: &str, key_id: &str, key: &SigningKey) -> String {
    let public_key = public_key_base64(key);
    format!(
        r#"manifest_version = 1
plugin_type = "viewer"
api_version = "0.1.0"
id = "{id}"
name = "CSV table"
version = "{version}"
key_id = "{key_id}"
public_key = "{public_key}"

[match]
extensions = ["csv", "tsv"]

[viewer]
outputs = ["text"]

[metadata]
description = "Shows CSV files as a table."
author = "rCommander tests"
license = "MIT"
min_app_version = "0.1.0"

[[settings]]
key = "separator"
type = "choice"
values = ["auto", "comma", "semicolon"]
default = "auto"
"#
    )
}

/// A package of [`viewer_component`] with [`viewer_manifest`], signed by `key` - or unsigned with
/// `signed` off, which only development mode installs.
///
/// # Panics
///
/// The packager refuses it, which a test helper may.
#[must_use]
pub fn viewer_package(
    id: &str,
    version: &str,
    key_id: &str,
    key: &SigningKey,
    signed: bool,
) -> Vec<u8> {
    let manifest = viewer_manifest(id, version, key_id, key);
    package_plugin(
        manifest.as_bytes(),
        &viewer_component(),
        &[],
        signed.then_some(key),
    )
    .expect("a valid test package")
}

/// [`viewer_manifest`] with `component`, signed by `key` as it is - without the packager's
/// checks, so a component the host refuses to compile still carries a valid signature: what an
/// author bypassing the packager would publish (RC-080-69's tests).
///
/// # Panics
///
/// The archive cannot be written, which a test helper may.
#[must_use]
pub fn viewer_package_unchecked(
    id: &str,
    version: &str,
    key_id: &str,
    key: &SigningKey,
    component: &[u8],
) -> Vec<u8> {
    use std::io::Write as _;

    let manifest = viewer_manifest(id, version, key_id, key);
    let digest = crate::package_digest(manifest.as_bytes(), component, &[]);
    let signature = crate::sign_detached(key, &digest);
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for (name, bytes) in [
        (crate::MANIFEST_MEMBER, manifest.as_bytes()),
        (crate::COMPONENT_MEMBER, component),
        (crate::SIGNATURE_MEMBER, signature.as_bytes()),
    ] {
        writer.start_file(name, options).expect("member");
        writer.write_all(bytes).expect("write member");
    }
    writer.finish().expect("archive").into_inner()
}

/// A package of the secret source `component` (a `testbed::secrets::SecretsBed` built, for
/// example) as plugin `id` named `Test source`, signed by `key` under `key_id`, with a 1 s time
/// limit per call and no `http` (RC-100-34's tests).
///
/// # Panics
///
/// The packager refuses it, which a test helper may.
#[must_use]
pub fn secrets_package(id: &str, key_id: &str, key: &SigningKey, component: &[u8]) -> Vec<u8> {
    secrets_package_with(id, key_id, key, component, "")
}

/// [`secrets_package`] with `extra` tables after the manifest's own (`[[settings]]`, RC-100-36).
///
/// # Panics
///
/// The packager refuses it, which a test helper may.
#[must_use]
pub fn secrets_package_with(
    id: &str,
    key_id: &str,
    key: &SigningKey,
    component: &[u8],
    extra: &str,
) -> Vec<u8> {
    secrets_package_speaking(id, (key_id, key), component, extra, &[])
}

/// [`secrets_package_with`] and its texts, a `locales/<language>.json` each.
///
/// # Panics
///
/// The packager refuses it, which a test helper may.
#[must_use]
pub fn secrets_package_speaking(
    id: &str,
    (key_id, key): (&str, &SigningKey),
    component: &[u8],
    extra: &str,
    locales: &[(String, Vec<u8>)],
) -> Vec<u8> {
    let public_key = public_key_base64(key);
    let manifest = format!(
        r#"manifest_version = 1
plugin_type = "secrets"
api_version = "{api}"
id = "{id}"
name = "Test source"
version = "1.0.0"
key_id = "{key_id}"
public_key = "{public_key}"

[metadata]
description = "A secret source for tests."
author = "rCommander tests"
license = "MIT"
min_app_version = "0.1.0"

[limits]
timeout_milliseconds = 1000
{extra}"#,
        api = rc_plugin_api::API_VERSION,
    );
    package_plugin(manifest.as_bytes(), component, locales, Some(key))
        .expect("a valid test package")
}

/// A package of the inventory `component` (a `testbed::inventory::InventoryBed` built) as plugin
/// `id` named `Test inventory`, signed by `key` under `key_id`, with a 1 s time limit per call
/// and no `http` (RC-100-39's tests).
///
/// # Panics
///
/// The packager refuses it, which a test helper may.
#[must_use]
pub fn inventory_package(id: &str, key_id: &str, key: &SigningKey, component: &[u8]) -> Vec<u8> {
    let public_key = public_key_base64(key);
    let manifest = format!(
        r#"manifest_version = 1
plugin_type = "inventory"
api_version = "{api}"
id = "{id}"
name = "Test inventory"
version = "1.0.0"
key_id = "{key_id}"
public_key = "{public_key}"

[metadata]
description = "An inventory for tests."
author = "rCommander tests"
license = "MIT"
min_app_version = "0.1.0"

[limits]
timeout_milliseconds = 1000
"#,
        api = rc_plugin_api::API_VERSION,
    );
    package_plugin(manifest.as_bytes(), component, &[], Some(key)).expect("a valid test package")
}

/// A package of the packer `component` (a `testbed::packer::PackerBed` built) as plugin `id`
/// named `Test packer`, the format `tst` over the extension `.tst` with the features `pack` and
/// `delete`, signed by `key` under `key_id`, with a 1 s time limit per call (RC-120-40's tests).
///
/// # Panics
///
/// The packager refuses it, which a test helper may.
#[must_use]
pub fn packer_package(id: &str, key_id: &str, key: &SigningKey, component: &[u8]) -> Vec<u8> {
    let public_key = public_key_base64(key);
    let manifest = format!(
        r#"manifest_version = 1
plugin_type = "packer"
api_version = "{api}"
id = "{id}"
name = "Test packer"
version = "1.0.0"
key_id = "{key_id}"
public_key = "{public_key}"

[match]
extensions = ["tst"]

[packer]
format = "tst"
features = ["pack", "delete"]

[metadata]
description = "A packer for tests."
author = "rCommander tests"
license = "MIT"
min_app_version = "0.1.0"

[limits]
timeout_milliseconds = 1000
"#,
        api = rc_plugin_api::API_VERSION,
    );
    package_plugin(manifest.as_bytes(), component, &[], Some(key)).expect("a valid test package")
}

/// A package of the compare `component` (a `testbed::compare::CompareBed` built) as plugin `id`
/// named `Test compare`, claiming `.json` and `.csv`, signed by `key` under `key_id`, with a 1 s
/// time limit per call (RC-100-41's tests).
///
/// # Panics
///
/// The packager refuses it, which a test helper may.
#[must_use]
pub fn compare_package(id: &str, key_id: &str, key: &SigningKey, component: &[u8]) -> Vec<u8> {
    let public_key = public_key_base64(key);
    let manifest = format!(
        r#"manifest_version = 1
plugin_type = "compare"
api_version = "{api}"
id = "{id}"
name = "Test compare"
version = "1.0.0"
key_id = "{key_id}"
public_key = "{public_key}"

[match]
extensions = ["json", "csv"]

[metadata]
description = "A compare plugin for tests."
author = "rCommander tests"
license = "MIT"
min_app_version = "0.1.0"

[limits]
timeout_milliseconds = 1000
"#,
        api = rc_plugin_api::API_VERSION,
    );
    package_plugin(manifest.as_bytes(), component, &[], Some(key)).expect("a valid test package")
}

/// A package of the content `component` (a `testbed::content::ContentBed` built) as plugin `id`
/// named `Test content`, the prefix `test` over `.png` and `.jpg`, signed by `key` under
/// `key_id`, with a 1 s time limit per call (RC-120-42's tests).
///
/// # Panics
///
/// The packager refuses it, which a test helper may.
#[must_use]
pub fn content_package(id: &str, key_id: &str, key: &SigningKey, component: &[u8]) -> Vec<u8> {
    let public_key = public_key_base64(key);
    let manifest = format!(
        r#"manifest_version = 1
plugin_type = "content"
api_version = "{api}"
id = "{id}"
name = "Test content"
version = "1.0.0"
key_id = "{key_id}"
public_key = "{public_key}"

[match]
extensions = ["png", "jpg"]

[content]
prefix = "test"

[metadata]
description = "A content plugin for tests."
author = "rCommander tests"
license = "MIT"
min_app_version = "0.1.0"

[limits]
timeout_milliseconds = 1000
"#,
        api = rc_plugin_api::API_VERSION,
    );
    package_plugin(manifest.as_bytes(), component, &[], Some(key)).expect("a valid test package")
}

/// A package of the file system `component` (a `testbed::filesystem::FilesystemBed` built) as
/// plugin `id` named `Test tree`, the scheme `testfs` with every feature but `whole_writes`,
/// signed by `key` under `key_id`, with a 1 s time limit per call (RC-120-41's tests).
///
/// # Panics
///
/// The packager refuses it, which a test helper may.
#[must_use]
pub fn filesystem_package(id: &str, key_id: &str, key: &SigningKey, component: &[u8]) -> Vec<u8> {
    let public_key = public_key_base64(key);
    let manifest = format!(
        r#"manifest_version = 1
plugin_type = "filesystem"
api_version = "{api}"
id = "{id}"
name = "Test tree"
version = "1.0.0"
key_id = "{key_id}"
public_key = "{public_key}"

[filesystem]
scheme = "testfs"
features = ["write", "append", "rename", "rename_folders", "mkdir", "delete", "set_mtime", "set_attributes", "free_space"]
case_sensitive = true

[metadata]
description = "A file system for tests."
author = "rCommander tests"
license = "MIT"
min_app_version = "0.1.0"

[limits]
timeout_milliseconds = 1000
"#,
        api = rc_plugin_api::API_VERSION,
    );
    package_plugin(manifest.as_bytes(), component, &[], Some(key)).expect("a valid test package")
}

/// A package of the connection `component` (a `testbed::filesystem::FilesystemBed::connection`
/// built) as plugin `id` named `Test storage`: the scheme `teststore`, the fields `region`
/// (required, `us-east-1`) and `bucket`, and the slots and the signature of S3-compatible storage
/// (RC-130-09's tests).
///
/// # Panics
///
/// The packager refuses it, which a test helper may.
#[must_use]
pub fn connection_package(id: &str, key_id: &str, key: &SigningKey, component: &[u8]) -> Vec<u8> {
    let public_key = public_key_base64(key);
    let manifest = format!(
        r#"manifest_version = 1
plugin_type = "connection"
api_version = "{api}"
id = "{id}"
name = "Test storage"
version = "1.0.0"
key_id = "{key_id}"
public_key = "{public_key}"

[filesystem]
scheme = "teststore"
features = ["write", "whole_writes", "rename", "mkdir", "delete"]
case_sensitive = true

[connection]
fields = [{{ key = "region", required = true, default = "us-east-1" }}, {{ key = "bucket" }}]

[capabilities]
net_http = {{ entered = true }}
secrets = ["access_key", "secret_key", "session_token"]
sign = {{ scheme = "aws-sigv4", service = "s3", region = "region", key_id = "access_key", secret = "secret_key", token = "session_token" }}

[metadata]
description = "A connection for tests."
author = "rCommander tests"
license = "MIT"
min_app_version = "0.1.0"

[limits]
timeout_milliseconds = 1000
"#,
        api = rc_plugin_api::API_VERSION,
    );
    package_plugin(manifest.as_bytes(), component, &[], Some(key)).expect("a valid test package")
}
