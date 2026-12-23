//! Manifests the unit tests share.

use crate::manifest::{PluginManifest, parse_manifest};

/// 32 zero bytes in base64: a well-formed key, which is all the manifest checks.
pub(crate) const PUBLIC_KEY: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";

/// A valid viewer manifest offering `outputs`, followed by `extra` (more TOML at the top level
/// goes before the first table, so `extra` holds tables only).
pub(crate) fn viewer_manifest_text(outputs: &[&str], extra: &str) -> String {
    let outputs = outputs
        .iter()
        .map(|output| format!("\"{output}\""))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        r#"
manifest_version = 1
plugin_type = "viewer"
api_version = "0.1.0"
id = "019d0000-0000-7000-8000-0000000000a1"
name = "Test bed"
version = "1.0.0"
key_id = "example-release-v1"
public_key = "{PUBLIC_KEY}"

[match]
extensions = ["csv", "tsv"]
magic = []
max_size = 268435456

[viewer]
outputs = [{outputs}]

[capabilities]

[metadata]
description = "A component the host's tests run."
author = "rCommander"
homepage = "https://example.net/test-bed"
license = "MIT"
min_app_version = "0.1.0"
{extra}
"#
    )
}

/// The parsed manifest of [`viewer_manifest_text`] without extras.
pub(crate) fn viewer_manifest(outputs: &[&str]) -> PluginManifest {
    parse_manifest(viewer_manifest_text(outputs, "").as_bytes()).expect("a valid manifest")
}

/// Two `[[settings]]` rows: a choice with a default, a text without one.
pub(crate) const SETTINGS: &str = r#"
[[settings]]
key = "format"
type = "choice"
values = ["as_is", "pretty"]
default = "as_is"

[[settings]]
key = "label"
type = "text"
"#;

/// [`viewer_manifest_text`] built against contract 0.2.0 (RC-100-14), followed by `extra`.
pub(crate) fn viewer_manifest_0_2(outputs: &[&str], extra: &str) -> PluginManifest {
    let text = viewer_manifest_text(outputs, extra)
        .replace("api_version = \"0.1.0\"", "api_version = \"0.2.0\"");
    parse_manifest(text.as_bytes()).expect("a valid manifest")
}

/// The same with `[limits]` set to `limits` (TOML lines).
pub(crate) fn viewer_manifest_with_limits(outputs: &[&str], limits: &str) -> PluginManifest {
    let text = viewer_manifest_text(outputs, &format!("\n[limits]\n{limits}\n"));
    parse_manifest(text.as_bytes()).expect("a valid manifest")
}

/// The plugin id the package tests install.
pub(crate) const PLUGIN_ID: &str = "019d0000-0000-7000-8000-0000000000a1";

/// A `.rcplug` made of exactly `members`, as a tampering hand would make one.
pub(crate) fn zip_package(members: &[(&str, &[u8])]) -> Vec<u8> {
    use std::io::Write as _;

    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for (name, bytes) in members {
        writer.start_file(*name, options).expect("member");
        writer.write_all(bytes).expect("write member");
    }
    writer.finish().expect("archive").into_inner()
}

/// The members of `package`, by name.
pub(crate) fn members(package: &[u8]) -> Vec<(String, Vec<u8>)> {
    use std::io::Read as _;

    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(package)).expect("archive");
    let names: Vec<String> = archive
        .file_names()
        .map(|name| name.expect("member name").into_owned())
        .collect();
    names
        .into_iter()
        .map(|name| {
            let mut bytes = Vec::new();
            archive
                .by_name(&name)
                .expect("member")
                .read_to_end(&mut bytes)
                .expect("read member");
            (name, bytes)
        })
        .collect()
}

/// `package` with the member `name` changed by `change`, every other member as signed.
pub(crate) fn tampered(package: &[u8], name: &str, change: impl Fn(&mut Vec<u8>)) -> Vec<u8> {
    let mut members = members(package);
    for (member, bytes) in &mut members {
        if member == name {
            change(bytes);
        }
    }
    let borrowed: Vec<(&str, &[u8])> = members
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
        .collect();
    zip_package(&borrowed)
}

/// A package whose `manifest` and `component` are signed by `key` as they are, without the
/// packager's checks: what an author bypassing them would publish.
pub(crate) fn signed_by_hand(
    manifest: &str,
    component: &[u8],
    key: &ed25519_dalek::SigningKey,
) -> Vec<u8> {
    let digest = crate::package_digest(manifest.as_bytes(), component, &[]);
    let signature = crate::sign_detached(key, &digest);
    zip_package(&[
        ("manifest.toml", manifest.as_bytes()),
        ("component.wasm", component),
        ("signature.ed25519", signature.as_bytes()),
    ])
}

/// A valid secret source's manifest granting `loopback`, or no `net_http` for `None`, followed by
/// `extra` (tables only).
pub(crate) fn secrets_manifest_text(loopback: Option<u16>, extra: &str) -> String {
    let grant = loopback.map_or_else(String::new, |port| {
        format!("net_http = {{ loopback = {port} }}")
    });
    format!(
        r#"
manifest_version = 1
plugin_type = "secrets"
api_version = "{api}"
id = "019d0000-0000-7000-8000-0000000000b1"
name = "Test source"
version = "1.0.0"
key_id = "example-release-v1"
public_key = "{PUBLIC_KEY}"

[capabilities]
{grant}

[metadata]
description = "A secret source the host's tests run."
author = "rCommander"

[limits]
timeout_milliseconds = 1000
{extra}"#,
        api = rc_plugin_api::API_VERSION,
    )
}

/// [`secrets_manifest_text`] parsed.
pub(crate) fn secrets_manifest(loopback: Option<u16>) -> PluginManifest {
    parse_manifest(secrets_manifest_text(loopback, "").as_bytes()).expect("a valid manifest")
}

/// A valid inventory's manifest (RC-100-39): `net_http = { entered = true }` and the slot
/// `api_token` when `http`, nothing granted otherwise; `extra` follows (tables only).
pub(crate) fn inventory_manifest_text(http: bool, extra: &str) -> String {
    let grants = if http {
        "net_http = { entered = true }\nsecrets = [\"api_token\"]"
    } else {
        ""
    };
    format!(
        r#"
manifest_version = 1
plugin_type = "inventory"
api_version = "{api}"
id = "019d0000-0000-7000-8000-0000000000c1"
name = "Test inventory"
version = "1.0.0"
key_id = "example-release-v1"
public_key = "{PUBLIC_KEY}"

[capabilities]
{grants}

[metadata]
description = "An inventory the host's tests run."
author = "rCommander"

[limits]
timeout_milliseconds = 1000
{extra}"#,
        api = rc_plugin_api::API_VERSION,
    )
}

/// [`inventory_manifest_text`] parsed.
pub(crate) fn inventory_manifest(http: bool) -> PluginManifest {
    parse_manifest(inventory_manifest_text(http, "").as_bytes()).expect("a valid manifest")
}

/// A compare plugin's manifest (RC-100-41) claiming `.json` and `.csv`, with `extra` appended.
pub(crate) fn compare_manifest_text(extra: &str) -> String {
    format!(
        r#"
manifest_version = 1
plugin_type = "compare"
api_version = "{api}"
id = "019d0000-0000-7000-8000-0000000000d1"
name = "Test compare"
version = "1.0.0"
key_id = "example-release-v1"
public_key = "{PUBLIC_KEY}"

[match]
extensions = ["json", "csv"]
max_size = 1000

[metadata]
description = "A compare plugin the host's tests run."
author = "rCommander"

[limits]
timeout_milliseconds = 1000
{extra}"#,
        api = rc_plugin_api::API_VERSION,
    )
}

/// [`compare_manifest_text`] parsed.
pub(crate) fn compare_manifest() -> PluginManifest {
    parse_manifest(compare_manifest_text("").as_bytes()).expect("a valid manifest")
}

/// A valid packer manifest of the current contract (RC-120-40): the format `tst`, claimed by
/// extension, with `features` (TOML strings, comma-separated) and `extra` after it.
pub(crate) fn packer_manifest_text(features: &str, extra: &str) -> String {
    format!(
        r#"
manifest_version = 1
plugin_type = "packer"
api_version = "{api}"
id = "019d0000-0000-7000-8000-0000000000e1"
name = "Test packer"
version = "1.0.0"
key_id = "example-release-v1"
public_key = "{PUBLIC_KEY}"

[match]
extensions = ["tst"]

[packer]
format = "tst"
features = [{features}]

[metadata]
description = "A packer the host's tests run."
author = "rCommander"

[limits]
timeout_milliseconds = 1000
{extra}"#,
        api = rc_plugin_api::API_VERSION,
    )
}

/// [`packer_manifest_text`] parsed, with every writing feature.
pub(crate) fn packer_manifest() -> PluginManifest {
    parse_manifest(packer_manifest_text(r#""pack", "modify", "delete""#, "").as_bytes())
        .expect("a valid manifest")
}

/// A valid content plugin's manifest of the current contract (RC-120-42): the prefix `test`,
/// `.png` and `.jpg` claimed, with `extra` appended.
pub(crate) fn content_manifest_text(extra: &str) -> String {
    format!(
        r#"
manifest_version = 1
plugin_type = "content"
api_version = "{api}"
id = "019d0000-0000-7000-8000-0000000000f1"
name = "Test content"
version = "1.0.0"
key_id = "example-release-v1"
public_key = "{PUBLIC_KEY}"

[match]
extensions = ["png", "jpg"]
max_size = 1000

[content]
prefix = "test"

[metadata]
description = "A content plugin the host's tests run."
author = "rCommander"

[limits]
timeout_milliseconds = 1000
{extra}"#,
        api = rc_plugin_api::API_VERSION,
    )
}

/// [`content_manifest_text`] parsed.
pub(crate) fn content_manifest() -> PluginManifest {
    parse_manifest(content_manifest_text("").as_bytes()).expect("a valid manifest")
}

/// A valid file system plugin's manifest of the current contract (RC-120-41): the tree `memfs`,
/// nothing granted.
#[cfg(test)]
pub(crate) fn filesystem_manifest_text() -> String {
    format!(
        r#"
manifest_version = 1
plugin_type = "filesystem"
api_version = "{api}"
id = "019d0000-0000-7000-8000-0000000000f2"
name = "Test tree"
version = "1.0.0"
key_id = "example-release-v1"
public_key = "{PUBLIC_KEY}"

[filesystem]
scheme = "memfs"
features = ["write", "append"]
case_sensitive = true

[capabilities]

[metadata]
description = "A plugin the host's tests run."
author = "rCommander"
"#,
        api = rc_plugin_api::API_VERSION,
    )
}

/// [`filesystem_manifest_text`] with `features` (TOML strings, comma-separated) and 1 s a call.
#[cfg(test)]
pub(crate) fn filesystem_manifest(features: &str) -> PluginManifest {
    let text = filesystem_manifest_text().replace(r#""write", "append""#, features)
        + "\n[limits]\ntimeout_milliseconds = 1000\n";
    parse_manifest(text.as_bytes()).expect("a valid manifest")
}

/// A valid connection plugin's manifest (RC-130-09): the tree `s3`, a form of two fields, three
/// slots and the host's signature.
#[cfg(test)]
pub(crate) fn connection_manifest_text() -> String {
    format!(
        r#"
manifest_version = 1
plugin_type = "connection"
api_version = "{api}"
id = "019d0000-0000-7000-8000-0000000000f3"
name = "Test storage"
version = "1.0.0"
key_id = "example-release-v1"
public_key = "{PUBLIC_KEY}"

[filesystem]
scheme = "s3"
features = ["write", "whole_writes", "rename", "mkdir", "delete"]
case_sensitive = true

[connection]
fields = [{{ key = "region", required = true, default = "us-east-1" }}, {{ key = "bucket" }}]

[capabilities]
net_http = {{ entered = true }}
secrets = ["access_key", "secret_key", "session_token"]
sign = {{ scheme = "aws-sigv4", service = "s3", region = "region", key_id = "access_key", secret = "secret_key", token = "session_token" }}

[metadata]
description = "A plugin the host's tests run."
author = "rCommander"
"#,
        api = rc_plugin_api::API_VERSION,
    )
}
