//! What a plugin author runs against their own package before publishing it
//! (`rcommander plugin conformance`, RC-100-12).
//!
//! Copied and adapted from rDownloader's `crates/rd-plugin-host/src/conformance.rs` at commit
//! 26c8592a6. The point is the same: "it worked on my machine" and "this rCommander will run it"
//! become one question. Everything checked here is something the host would otherwise tell the
//! author only through a person's bug report: a manifest field out of bounds, an import the
//! manifest never granted, a world that does not match, and one behavioural question per kind
//! (`questions.rs`) - for a viewer, what it does with an empty file; for a secret source and an
//! inventory, what it does when its service does not answer (RC-100-33, RC-100-39); for a compare
//! plugin, what it finds between two identical files (RC-100-41); for a packer, what it does with
//! an empty file of its format (RC-120-40); for a content plugin, what it reads from an empty file
//! (RC-120-42); for a file system, whether its root lists and a missing path is not found
//! (RC-120-41).
//!
//! Adapted: rCommander's kinds (the viewer in stage 1; `docs/plugins.md`, "SDK" names the
//! question of each later kind), no network to refuse (no viewer is granted one), and English
//! as the only required language, which verification already holds - rDownloader's
//! `locales_required` has nothing to ask a third-party plugin. The plugins rCommander bundles
//! ship all four of its languages; the repository's `plugin_catalogues` lint holds them to it
//! (RC-110-85).
//!
//! Deliberately not here: whether the plugin shows a real file correctly. A package that passes
//! every check can still be wrong about its format; the report says what was verified, not that
//! the plugin is good.

use serde::Serialize;

mod questions;

use crate::{
    CompareOptions, ComparePlugin, ConnectionOptions, ConnectionPlugin, ContentOptions,
    ContentPlugin, FilesystemOptions, FilesystemPlugin, InventoryOptions, InventoryPlugin,
    PackerOptions, PackerPlugin, PluginType, PluginVerifier, SecretsOptions, SecretsPlugin,
    VerifiedPackage, ViewerOptions, ViewerPlugin, net_http,
};

/// What the `package` check covers, named because a run stops there when it fails.
const PACKAGE_ABOUT: &str = "The package verifies as it would on install: archive, manifest, API \
     version, locales, signature, limits, and every import the manifest grants";
const WORLD_ABOUT: &str = "The component exports the world its plugin type requires";

/// One verified property.
#[derive(Debug, Serialize)]
pub struct ConformanceCheck {
    /// Stable identifier, so a CI job can act on a specific failure.
    pub id: &'static str,
    /// What this check is about, in one line.
    pub about: &'static str,
    pub passed: bool,
    /// Why it failed, or what it found.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// The result of one conformance run.
#[derive(Debug, Serialize)]
pub struct ConformanceReport {
    pub plugin_id: Option<String>,
    pub name: Option<String>,
    pub version: Option<String>,
    pub plugin_type: Option<String>,
    pub passed: bool,
    pub checks: Vec<ConformanceCheck>,
}

impl ConformanceReport {
    fn push(&mut self, id: &'static str, about: &'static str, result: Result<(), String>) {
        let (passed, detail) = match result {
            Ok(()) => (true, None),
            Err(detail) => (false, Some(detail)),
        };
        self.passed &= passed;
        self.checks.push(ConformanceCheck {
            id,
            about,
            passed,
            detail,
        });
    }

    /// The report as lines a person reads: the plugin, then one line per check and its detail.
    #[must_use]
    pub fn text(&self) -> String {
        let mut text = String::new();
        if let (Some(name), Some(version)) = (&self.name, &self.version) {
            let kind = self.plugin_type.as_deref().unwrap_or("?");
            text.push_str(&format!("{name} {version} ({kind})\n"));
        }
        for check in &self.checks {
            let mark = if check.passed { "ok  " } else { "FAIL" };
            text.push_str(&format!("  [{mark}] {} - {}\n", check.id, check.about));
            if let Some(detail) = &check.detail {
                text.push_str(&format!("         {detail}\n"));
            }
        }
        text
    }
}

/// Checks one `.rcplug` and reports every property separately.
///
/// A failing check never stops the run where the next one can still be asked: an author wants
/// the whole list, not the first thing that went wrong.
pub async fn check_package(bytes: &[u8], verifier: &PluginVerifier) -> ConformanceReport {
    let mut report = ConformanceReport {
        plugin_id: None,
        name: None,
        version: None,
        plugin_type: None,
        passed: true,
        checks: Vec::new(),
    };

    // Verification covers the archive, the manifest, the API version, the locales, the
    // signature, the limits and the component's imports in one step, exactly as installation
    // does - so it is one check, not six that would always pass after it.
    let package = match verifier.verify_bytes(bytes) {
        Ok(package) => {
            report.push("package", PACKAGE_ABOUT, Ok(()));
            package
        }
        Err(error) => {
            report.push("package", PACKAGE_ABOUT, Err(format!("{error:#}")));
            return report;
        }
    };
    let manifest = &package.manifest;
    report.plugin_id = Some(manifest.id.clone());
    report.name = Some(manifest.name.clone());
    report.version = Some(manifest.version.clone());
    report.plugin_type = Some(manifest.plugin_type.as_str().to_owned());

    // Instantiating against the world the type declares is the only way to find out that the
    // exports line up: a component missing one compiles and fails at the first call - on a
    // person's file.
    match instantiate(&package) {
        Ok(built) => {
            report.push("world", WORLD_ABOUT, Ok(()));
            let answer = questions::ask(&built, manifest).await;
            report.push(answer.id, answer.about, answer.result);
        }
        Err(detail) => report.push("world", WORLD_ABOUT, Err(detail)),
    }
    report
}

/// A built plugin of a kind with a question.
pub(crate) enum Built {
    Viewer(Box<ViewerPlugin>),
    Secrets(Box<SecretsPlugin>),
    Inventory(Box<InventoryPlugin>),
    Compare(Box<ComparePlugin>),
    Packer(Box<PackerPlugin>),
    Content(Box<ContentPlugin>),
    Filesystem(Box<FilesystemPlugin>),
    /// A connection plugin's tree without a server (RC-130-09).
    Connection(Box<FilesystemPlugin>),
}

/// Builds the package as the host would.
fn instantiate(package: &VerifiedPackage) -> Result<Built, String> {
    match package.manifest.plugin_type {
        PluginType::Viewer => ViewerPlugin::new(
            &package.manifest,
            &package.component,
            ViewerOptions::default(),
        )
        .map(|viewer| Built::Viewer(Box::new(viewer)))
        .map_err(|failure| format!("the component is refused: {failure}")),
        // Asked without a service: the port it is granted is refused, so the run reaches nothing.
        PluginType::Secrets => {
            let refused_ports = net_http(&package.manifest)
                .ok()
                .flatten()
                .map(|grant| vec![grant.loopback])
                .unwrap_or_default();
            SecretsPlugin::new(
                &package.manifest,
                &package.component,
                SecretsOptions {
                    refused_ports,
                    ..SecretsOptions::default()
                },
            )
            .map(|source| Built::Secrets(Box::new(source)))
            .map_err(|failure| format!("the component is refused: {failure}"))
        }
        // Asked without an address (RC-100-39): every request is denied, so the run reaches
        // nothing and sends no token.
        PluginType::Inventory => InventoryPlugin::new(
            &package.manifest,
            &package.component,
            InventoryOptions::default(),
        )
        .map(|inventory| Built::Inventory(Box::new(inventory)))
        .map_err(|failure| format!("the component is refused: {failure}")),
        // Its own settings at their defaults: one that wants a licence runs without it (RC-100-41).
        PluginType::Compare => ComparePlugin::new(
            &package.manifest,
            &package.component,
            CompareOptions::default(),
        )
        .map(|compare| Built::Compare(Box::new(compare)))
        .map_err(|failure| format!("the component is refused: {failure}")),
        PluginType::Packer => PackerPlugin::new(
            &package.manifest,
            &package.component,
            PackerOptions::default(),
        )
        .map(|packer| Built::Packer(Box::new(packer)))
        .map_err(|failure| format!("the component is refused: {failure}")),
        PluginType::Content => ContentPlugin::new(
            &package.manifest,
            &package.component,
            ContentOptions::default(),
        )
        .map(|content| Built::Content(Box::new(content)))
        .map_err(|failure| format!("the component is refused: {failure}")),
        // Nobody answers its questions: a tree has its root without a person.
        PluginType::Filesystem => FilesystemPlugin::new(
            &package.manifest,
            &package.component,
            FilesystemOptions::default(),
        )
        .map(|tree| Built::Filesystem(Box::new(tree)))
        .map_err(|failure| format!("the component is refused: {failure}")),
        // Without a connection: no field, no address, every request denied.
        PluginType::Connection => ConnectionPlugin::new(
            &package.manifest,
            &package.component,
            FilesystemOptions::default(),
        )
        .and_then(|plugin| plugin.connect(ConnectionOptions::default()))
        .map(|tree| Built::Connection(Box::new(tree)))
        .map_err(|failure| format!("the component is refused: {failure}")),
        PluginType::Unknown(ref other) => Err(format!("unknown plugin type `{other}`")),
    }
}

#[cfg(test)]
#[path = "conformance_tests.rs"]
mod tests;
