//! The question of a tree of files (RC-120-41): its root is there and lists to its end, a path
//! that is not there is `not-found`, and a path no caller would send is refused rather than found. One
//! that tells the version of a file reads no other one (RC-130-13).

use std::sync::{Arc, atomic::AtomicBool};

use rc_plugin_api::filesystem::{EntryKind, is_version_changed};
use rc_plugin_types::{Failure, FailureKind};

use super::broken;
use crate::{Asker, FilesystemPlugin, FilesystemSession, MemorySink, NobodyAsks};

/// The most batches the question reads of the root: enough for any tree a package brings, and an
/// end for one whose cursor never ends.
const MAX_BATCHES: u32 = 1_000;
/// A path no tree has.
const MISSING: &str = "/rcommander-conformance/not-there";
/// A version no plugin hands out.
const NO_VERSION: &str = "rcommander conformance: no version";
/// Paths the host never sends, since it checks every name: a plugin that finds something there
/// resolves names nobody checked.
const HOSTILE: [&str; 3] = [
    "/../rcommander-conformance",
    "/rcommander-conformance/../../not-there",
    "/rcommander\\..\\conformance\u{0}",
];

pub(super) async fn tree(plugin: &FilesystemPlugin) -> Result<(), String> {
    let asker: Arc<dyn Asker> = Arc::new(NobodyAsks);
    let mut session = plugin
        .open(Arc::new(AtomicBool::new(false)))
        .await
        .map_err(|failure| format!("`open` failed: {}", said(&failure)))?;
    let file = root(&mut session, &asker).await?;
    if let Some(file) = file {
        another_version(&mut session, &asker, &file).await?;
    }
    missing(
        "stat",
        MISSING,
        session.stat(&asker, MISSING).await.map(|_| ()),
    )?;
    missing(
        "list",
        MISSING,
        session.list(&asker, MISSING, None).await.map(|_| ()),
    )?;
    for path in HOSTILE {
        refused(path, session.stat(&asker, path).await.map(|_| ()))?;
    }
    Ok(())
}

/// A connection without an address: every request is denied, so there is nothing to find, and every
/// call has to say so by itself.
pub(super) async fn offline(plugin: &FilesystemPlugin) -> Result<(), String> {
    let asker: Arc<dyn Asker> = Arc::new(NobodyAsks);
    let mut session = plugin
        .open(Arc::new(AtomicBool::new(false)))
        .await
        .map_err(|failure| format!("`open` failed: {}", said(&failure)))?;
    for (call, answer) in [
        ("stat", session.stat(&asker, "/").await.map(|_| ())),
        ("list", session.list(&asker, "/", None).await.map(|_| ())),
        ("stat", session.stat(&asker, MISSING).await.map(|_| ())),
    ] {
        if let Err(failure) = answer
            && let Some(why) = broken(&failure)
        {
            return Err(format!("`{call}` without a server ended in {why}"));
        }
    }
    for path in HOSTILE {
        refused(path, session.stat(&asker, path).await.map(|_| ()))?;
    }
    Ok(())
}

/// The root is a folder and lists to its end; the path of a file in it, if there is one.
async fn root(
    session: &mut FilesystemSession,
    asker: &Arc<dyn Asker>,
) -> Result<Option<String>, String> {
    let root = session
        .stat(asker, "/")
        .await
        .map_err(|failure| format!("`stat` of `/` failed: {}", said(&failure)))?;
    if root.kind != EntryKind::Folder {
        return Err("`stat` of `/` answers something other than a folder".to_owned());
    }
    let mut cursor = None;
    let mut file = None;
    for _ in 0..MAX_BATCHES {
        let batch = session
            .list(asker, "/", cursor.as_deref())
            .await
            .map_err(|failure| format!("`list` of `/` failed: {}", said(&failure)))?;
        file = file.or_else(|| {
            let mut entries = batch.entries.iter();
            let found = entries.find(|entry| entry.kind == EntryKind::File)?;
            Some(format!("/{}", found.name))
        });
        if batch.next.is_none() {
            return Ok(file);
        }
        cursor = batch.next;
    }
    Err(format!(
        "`list` of `/` does not end within {MAX_BATCHES} batches"
    ))
}

/// A plugin that knows the version of `file` answers `version.changed` for a version it is not, and
/// hands out no byte: a copy pinned to one version relies on it.
async fn another_version(
    session: &mut FilesystemSession,
    asker: &Arc<dyn Asker>,
    file: &str,
) -> Result<(), String> {
    let known = session
        .stat_version(asker, file)
        .await
        .map_err(|failure| format!("`stat-version` of `{file}` failed: {}", said(&failure)))?;
    if known.is_none() {
        return Ok(());
    }
    let sink = MemorySink::new();
    let read = session
        .read_version(asker, file, NO_VERSION, 0, 1, Box::new(sink.clone()))
        .await;
    match read {
        Err(failure) if is_version_changed(&failure) && sink.contents().is_empty() => Ok(()),
        Err(failure) if is_version_changed(&failure) => Err(
            "`read-version` of a version that is not there wrote bytes before it failed".to_owned(),
        ),
        Err(failure) => Err(format!(
            "`read-version` of a version that is not there is not `version.changed`: {}",
            said(&failure)
        )),
        Ok(_) => Err("`read-version` reads a version that is not there".to_owned()),
    }
}

/// A path that is not there: `not-found` and nothing else, since a copy asks before it writes.
fn missing(call: &str, path: &str, outcome: Result<(), Failure>) -> Result<(), String> {
    match outcome {
        Err(failure) if failure.kind == FailureKind::NotFound => Ok(()),
        Err(failure) => Err(format!(
            "`{call}` of the missing `{path}` is not `not-found`: {}",
            said(&failure)
        )),
        Ok(()) => Err(format!("`{call}` answers the missing `{path}`")),
    }
}

/// A path nobody checked: any refusal of the plugin's own, no crash and no entry.
fn refused(path: &str, outcome: Result<(), Failure>) -> Result<(), String> {
    let shown = path.escape_default();
    match outcome {
        Ok(()) => Err(format!("`stat` finds something at `{shown}`")),
        Err(failure) => match broken(&failure) {
            Some(why) => Err(format!("`stat` of `{shown}` ended in {why}")),
            None => Ok(()),
        },
    }
}

/// What a failure says, for the report.
fn said(failure: &Failure) -> String {
    broken(failure).unwrap_or_else(|| {
        failure
            .code()
            .map_or_else(|| format!("{:?}", failure.kind), str::to_owned)
    })
}

#[cfg(test)]
#[path = "filesystem_tests.rs"]
mod tests;
