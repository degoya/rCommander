//! One behavioural question per plugin kind (`docs/plugins.md`, "SDK"): stage 1 asks the viewer
//! `viewer_empty_source`, contract 0.3.0 the secret source `secrets_no_service` (RC-100-33),
//! contract 0.4.0 the inventory `inventory_no_service` (RC-100-39), contract 0.6.0 the compare
//! plugin `compare_identical` (RC-100-41), contract 0.7.0 the packer `packer_empty_archive`
//! (RC-120-40), contract 0.8.0 the content plugin `content_empty_source` (RC-120-42), contract
//! 0.9.0 the file system `filesystem_tree` (RC-120-41).
//!
//! Copied and adapted from rDownloader's `crates/rd-plugin-host/src/conformance/questions.rs` at
//! commit 26c8592a6 (RD-1280-19): instantiating a component proves its exports line up with its
//! world; it says nothing about what the plugin answers. Each question asks the built component
//! one thing a plugin of its kind must get right without a network and that no real input can
//! stand in for later. Every question splits in two: the calls into the component ([`ask`]) and
//! a judge over their outcome ([`judge_empty_source`]), which the tests feed the answer a broken
//! component would give. A trap is never a refusal: a plugin that crashes on an input is wrong
//! about it, whatever it meant to say.
//!
//! The `id` of each question is its stable code, the one a CI job acts on.

use std::sync::{Arc, atomic::AtomicBool};

use rc_plugin_api::{
    content::Answer as FieldAnswer,
    viewer::{Output, Purpose, Theme},
};
use rc_plugin_types::Failure;

mod filesystem;

use super::Built;
use crate::{
    BytesSource, ComparePlugin, ContentPlugin, InventoryPlugin, MemorySink, PackerPlugin,
    PluginManifest, SecretsPlugin, ViewerPlugin, failure::codes,
};

/// The codes of a call that did not answer, or answered against the rules: the plugin trapped,
/// ran out of time, fuel or memory, or broke a rule of its output.
const BROKEN_CODES: [&str; 6] = [
    codes::PLUGIN_CRASHED,
    codes::PLUGIN_TIMED_OUT,
    codes::PLUGIN_OUT_OF_FUEL,
    codes::PLUGIN_OUT_OF_MEMORY,
    codes::PLUGIN_BAD_OUTPUT,
    codes::PLUGIN_LISTING_TOO_LARGE,
];

/// One answered question.
pub(super) struct Answer {
    pub(super) id: &'static str,
    pub(super) about: &'static str,
    pub(super) result: Result<(), String>,
}

/// Asks the built plugin its kind's question.
pub(super) async fn ask(built: &Built, manifest: &PluginManifest) -> Answer {
    match built {
        Built::Viewer(viewer) => Answer {
            id: "viewer_empty_source",
            about: "The viewer answers an empty file of a type it claims without crashing: \
                    probe, open and the first output it names end in an answer or a refusal",
            result: empty_source(viewer, manifest).await,
        },
        Built::Secrets(source) => Answer {
            id: "secrets_no_service",
            about: "The secret source answers while its service does not: status and a search \
                    end in an answer or a refusal, not a crash",
            result: no_service(source).await,
        },
        Built::Inventory(inventory) => Answer {
            id: "inventory_no_service",
            about: "The inventory answers while its system does not: list ends in an answer or \
                    a refusal, not a crash",
            result: no_inventory(inventory).await,
        },
        Built::Compare(compare) => Answer {
            id: "compare_identical",
            about: "The compare plugin finds no change between two identical empty files of a \
                    type it claims: status and compare end in an answer without changes or a \
                    refusal, not a crash",
            result: identical(compare, manifest).await,
        },
        Built::Packer(packer) => Answer {
            id: "packer_empty_archive",
            about: "The packer answers an empty file of a type it claims without crashing: open \
                    and the whole listing end in an answer the host accepts or a refusal",
            result: empty_archive(packer, manifest).await,
        },
        Built::Content(content) => Answer {
            id: "content_empty_source",
            about: "The content plugin names its fields and answers every one of an empty file of \
                    a type it claims, slow or not: a value the host accepts, none or a refusal, \
                    not a crash",
            result: no_content(content, manifest).await,
        },
        Built::Filesystem(tree) => Answer {
            id: "filesystem_tree",
            about: "The file system has its root: `/` is a folder and lists to its end, a path \
                    that is not there answers not-found, and a path with `..` in it is refused",
            result: filesystem::tree(tree).await,
        },
        Built::Connection(tree) => Answer {
            id: "connection_offline",
            about: "Without a server every call of the connection comes to an answer or a refusal, \
                    not a crash, and a path with `..` in it is refused",
            result: filesystem::offline(tree).await,
        },
    }
}

/// The most entries the question lets an empty file list.
const EMPTY_ARCHIVE_ENTRIES: u64 = 4096;

/// `open` of an empty file named like one the manifest claims, then `list` to its end. What a
/// packer lists is checked on every call as it is in a panel; no archive of a format the host
/// does not know can be handed in here, so the hostile ones are the host's own tests.
async fn empty_archive(packer: &PackerPlugin, manifest: &PluginManifest) -> Result<(), String> {
    let name = manifest.matching.extensions.first().map_or_else(
        || "conformance".to_owned(),
        |ext| format!("conformance.{ext}"),
    );
    let archive: Arc<dyn crate::SourceReader> = Arc::new(BytesSource::new(&name, Vec::new()));
    let opened = packer
        .open(
            archive,
            None,
            EMPTY_ARCHIVE_ENTRIES,
            Arc::new(AtomicBool::new(false)),
        )
        .await;
    let mut session = match opened {
        Ok(session) => session,
        Err(failure) => return judge_empty_source("open", Err(failure)),
    };
    loop {
        match session.list().await {
            Ok(batch) if batch.is_empty() => return Ok(()),
            Ok(_) => {}
            Err(failure) => return judge_empty_source("list", Err(failure)),
        }
    }
}

/// `fields`, then every (field, unit) pair of an empty file named like one the manifest claims,
/// first as the file is shown, then with slow values allowed.
async fn no_content(content: &ContentPlugin, manifest: &PluginManifest) -> Result<(), String> {
    let fields = match content.fields().await {
        Ok(fields) if fields.is_empty() => return Err("`fields` names no field".to_owned()),
        Ok(fields) => fields,
        Err(failure) => return judge_empty_source("fields", Err(failure)),
    };
    let wanted: Vec<(u32, u32)> = (0_u32..)
        .zip(&fields)
        .flat_map(|(index, field)| {
            let units = u32::try_from(field.units.len().max(1)).unwrap_or(1);
            (0..units).map(move |unit| (index, unit))
        })
        .collect();
    let name = manifest.matching.extensions.first().map_or_else(
        || "conformance".to_owned(),
        |ext| format!("conformance.{ext}"),
    );
    let mut session = match content.session().await {
        Ok(session) => session,
        Err(failure) => return judge_empty_source("session", Err(failure)),
    };
    for slow_allowed in [false, true] {
        let source: Arc<dyn crate::SourceReader> = Arc::new(BytesSource::new(&name, Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let answers = match session
            .get(source, &fields, &wanted, slow_allowed, stop)
            .await
        {
            Ok(answers) => answers,
            Err(failure) => return judge_empty_source("get", Err(failure)),
        };
        for ((field, _), answer) in wanted.iter().zip(answers) {
            if let FieldAnswer::Failed(failure) = answer {
                let name = usize::try_from(*field)
                    .ok()
                    .and_then(|index| fields.get(index))
                    .map_or("get", |field| field.name.as_str());
                judge_empty_source(name, Err(failure))?;
            }
        }
    }
    Ok(())
}

/// `status`, then `compare` of two empty files named like one the manifest claims: an answer
/// listing a change between two identical files is wrong.
async fn identical(compare: &ComparePlugin, manifest: &PluginManifest) -> Result<(), String> {
    judge_empty_source("status", compare.status().await.map(|_| ()))?;
    let name = manifest.matching.extensions.first().map_or_else(
        || {
            manifest
                .matching
                .names
                .iter()
                .find(|name| !name.contains('*'))
                .cloned()
                .unwrap_or_else(|| "conformance".to_owned())
        },
        |ext| format!("conformance.{ext}"),
    );
    let source =
        || -> Arc<dyn crate::SourceReader> { Arc::new(BytesSource::new(&name, Vec::new())) };
    let compared = compare
        .compare(source(), source(), Arc::new(AtomicBool::new(false)))
        .await;
    match compared {
        Ok(comparison) if !comparison.is_equal() => Err(format!(
            "`compare` found {} changes between two identical files",
            comparison.summary.total()
        )),
        other => judge_empty_source("compare", other.map(|_| ())),
    }
}

/// `list` with every request refused, as when the inventory's server is not reachable.
async fn no_inventory(inventory: &InventoryPlugin) -> Result<(), String> {
    judge_empty_source("list", inventory.list().await.map(|_| ()))
}

/// `status` and `search` with every request refused, as when the manager is not running.
async fn no_service(source: &SecretsPlugin) -> Result<(), String> {
    judge_empty_source("status", source.status().await.map(|_| ()))?;
    judge_empty_source("search", source.search("conformance", 5).await.map(|_| ()))
}

/// `probe`, `open` and the first output of an empty file named like one the manifest claims.
async fn empty_source(viewer: &ViewerPlugin, manifest: &PluginManifest) -> Result<(), String> {
    // An exact name (RC-100-80) when the plugin claims no extension: `Dockerfile`, `PKGBUILD`.
    let exact = || {
        manifest
            .matching
            .names
            .iter()
            .find(|name| !name.contains('*'))
            .cloned()
    };
    let name = manifest.matching.extensions.first().map_or_else(
        || exact().unwrap_or_else(|| "conformance".to_owned()),
        |ext| format!("conformance.{ext}"),
    );
    let source = || Arc::new(BytesSource::new(&name, Vec::new()));
    judge_empty_source("probe", viewer.probe(source()).await.map(|_| ()))?;
    let theme = Theme {
        dark: false,
        background: "#ffffff".to_owned(),
        foreground: "#1b1b1b".to_owned(),
        accent: "#0078d4".to_owned(),
    };
    let opened = viewer
        .open(
            source(),
            Purpose::Lister,
            &theme,
            Arc::new(AtomicBool::new(false)),
        )
        .await;
    let mut session = match opened {
        Ok(session) => session,
        // A refusal of an empty file is an answer; only a broken call fails the question.
        Err(failure) => return judge_empty_source("open", Err(failure)),
    };
    let Some(first) = session.document().outputs.first().copied() else {
        return Err("open named no output".to_owned());
    };
    let pages = session.document().pages.unwrap_or(0);
    let outcome = match first {
        Output::Text | Output::Highlighted | Output::Markdown => {
            session.text(Box::new(MemorySink::new())).await.map(|_| ())
        }
        Output::Image => session.image(Box::new(MemorySink::new())).await.map(|_| ()),
        Output::Tree => session.children(None).await.map(|_| ()),
        Output::Pages if pages == 0 => Ok(()),
        Output::Pages => session
            .page(0, 64, 64, Box::new(MemorySink::new()))
            .await
            .map(|_| ()),
    };
    judge_empty_source(first.as_str(), outcome)
}

/// An answer or a refusal passes; a trap, an exhausted budget or an answer against the rules
/// does not.
pub(super) fn judge_empty_source(call: &str, outcome: Result<(), Failure>) -> Result<(), String> {
    match outcome {
        Ok(()) => Ok(()),
        Err(failure) => match broken(&failure) {
            Some(why) => Err(format!("`{call}` of an empty file ended in {why}")),
            None => Ok(()),
        },
    }
}

/// The code of a call that did not answer or broke a rule, with its reason; `None` for a refusal
/// of the plugin's own.
fn broken(failure: &Failure) -> Option<String> {
    let code = failure
        .code
        .as_deref()
        .filter(|code| BROKEN_CODES.contains(code))?;
    let reason = failure
        .params
        .get("reason")
        .or_else(|| failure.params.get("what"))
        .map(|value| format!(" ({value})"))
        .unwrap_or_default();
    Some(format!("{code}{reason}"))
}

#[cfg(test)]
#[path = "questions_tests.rs"]
mod tests;
