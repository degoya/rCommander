//! Folders or files the program was started with (`rcommander <path> [<path>]`): one path goes to
//! the active panel, two go to the left and the right panel. A panel shows a folder as it is, or
//! a file's folder with the cursor on the file when the file is listed (a hidden file is not,
//! unless hidden files are shown). Arguments after the second are ignored; an empty argument shows
//! nothing in its panel, a `file://` address is read by the engine's own parser (`rc_engine::file_url`), and a
//! path that does not exist is logged and left alone. A path named like a subcommand (`mcp`,
//! `backup`, `plugin`, ...) or `help` is written `./mcp` or after `--` (`rcommander -- mcp`).
//!
//! The folder goes to the engine as a `file://` location, so a panel restored on a server or in
//! an archive still shows the local folder. The disk is looked at once the window runs, in a task
//! with the limit of the start folders (`DETAIL_TIMEOUT`), after the restored workspace is applied
//! and only when a path was given.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use iced::Task;
use rc_engine::{Command, CursorTarget, DETAIL_TIMEOUT, Engine, PanelId, file_url};

use crate::app::{Job, Message, run_job};

/// The paths the program was started with, one slot per argument; `None` where it cannot be read.
static OPENED: OnceLock<Vec<Option<PathBuf>>> = OnceLock::new();

/// What to show: a folder as a `file://` location, and the name to put the cursor on.
#[derive(Debug, PartialEq, Eq)]
pub struct Target {
    pub folder: String,
    pub select: Option<String>,
}

/// The argument as an absolute path; `None` for a `file://` address that cannot be read.
fn read(arg: OsString) -> Option<PathBuf> {
    let path = match arg.to_str().and_then(file_url::local_path) {
        Some(Ok(path)) => PathBuf::from(path),
        Some(Err(reason)) => {
            tracing::warn!(%reason, "the file address to show cannot be read");
            return None;
        }
        None => PathBuf::from(arg),
    };
    Some(std::path::absolute(&path).unwrap_or(path))
}

/// The paths to show among the program's arguments: the first two, in order, each made absolute.
/// An empty or unreadable one keeps its place, so a second path never moves to the first panel.
pub fn pick(args: Vec<OsString>) -> Vec<Option<PathBuf>> {
    args.into_iter()
        .take(2)
        .map(|arg| if arg.is_empty() { None } else { read(arg) })
        .collect()
}

/// Remembers the paths to show among `args` for the window's start.
pub fn remember(args: Vec<OsString>) {
    let picked = pick(args);
    if picked.iter().any(Option::is_some) {
        // A second call keeps the first: the program starts once.
        let _ = OPENED.set(picked);
    }
}

/// The panels the paths go to: one path to the active panel, two to the left and the right one.
pub fn panels_for(paths: usize, active: PanelId) -> Vec<PanelId> {
    if paths == 1 {
        vec![active]
    } else {
        vec![PanelId::Left, PanelId::Right]
    }
}

/// The result to report after `shown`: the first failure stays, otherwise the latest result.
pub fn report(kept: Message, shown: Message) -> Message {
    if matches!(kept, Message::Done(_, Ok(()))) {
        shown
    } else {
        kept
    }
}

/// `text` without a Windows verbatim prefix: `\\?\C:\data` is `C:\data`, `\\?\UNC\s\x` is `\\s\x`.
fn without_verbatim(text: &str) -> String {
    if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{share}")
    } else if let Some(plain) = text.strip_prefix(r"\\?\") {
        plain.to_owned()
    } else {
        text.to_owned()
    }
}

/// `path` as a `file://` location the engine reads as this machine's, whatever the panel shows.
pub fn location(path: &Path) -> Option<String> {
    let text = without_verbatim(path.to_str()?);
    let text = text.as_str();
    let slashed = if cfg!(windows) {
        text.replace('\\', "/")
    } else {
        text.to_owned()
    };
    let drive = slashed.as_bytes().get(1) == Some(&b':');
    if cfg!(windows) && !drive {
        // A share has no file location; the plain path is the engine's to read.
        return Some(text.to_owned());
    }
    let mut written = String::from("file://");
    if !slashed.starts_with('/') {
        written.push('/');
    }
    for byte in slashed.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' | b':' => {
                written.push(char::from(byte));
            }
            other => written.push_str(&format!("%{other:02X}")),
        }
    }
    Some(written)
}

/// What `path` shows: a folder as it is, anything else in its folder - a broken link too. The
/// path is first resolved through its links, as the engine folds `..` lexically; when that fails
/// the absolute path stays. A path that is gone is logged and shows nothing.
pub fn target(path: &Path) -> Option<Target> {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let is_dir = match std::fs::metadata(&path) {
        Ok(meta) => meta.is_dir(),
        Err(_) if std::fs::symlink_metadata(&path).is_ok() => false,
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "the path to show does not exist");
            return None;
        }
    };
    if is_dir {
        return Some(Target {
            folder: location(&path)?,
            select: None,
        });
    }
    let name = path.file_name()?.to_str()?.to_owned();
    Some(Target {
        folder: location(path.parent()?)?,
        select: Some(name),
    })
}

/// Shows `path` in `panel`: the folder first, a failure of it reported as any command's; the
/// cursor is best effort, since the file may be hidden or not yet listed.
async fn show(engine: &Engine, panel: PanelId, path: PathBuf) -> Message {
    let looked = tokio::task::spawn_blocking(move || target(&path));
    let found = tokio::time::timeout(DETAIL_TIMEOUT, looked).await;
    let Some(Target { folder, select }) = found.ok().and_then(Result::ok).flatten() else {
        tracing::warn!(?panel, "the path to show could not be looked at in time");
        return Message::Done(panel, Ok(()));
    };
    // A terminal view is left first, as a folder jump from the files view would.
    let files = Command::ShowFiles { panel: Some(panel) };
    let navigate = Command::Navigate {
        panel: Some(panel),
        path: folder,
    };
    let shown = run_job(
        engine,
        Job {
            panel,
            commands: vec![files, navigate],
        },
    )
    .await;
    let name = select.filter(|_| matches!(shown, Message::Done(_, Ok(()))));
    if let Some(name) = name {
        let target = CursorTarget::Name(name);
        // Not listed (hidden, or listed in a later batch): the folder stays as shown.
        let _ = engine
            .dispatch(Command::SetCursor {
                panel: Some(panel),
                target,
            })
            .await;
    }
    shown
}

/// The task that shows the paths the program was started with; `None` without any. One path goes
/// to the active panel, two to the left and the right panel.
pub fn start_task(engine: Engine) -> Option<Task<Message>> {
    let paths = OPENED.get()?.clone();
    Some(Task::future(async move {
        // The panel is read once the workspace is applied.
        let panels = panels_for(paths.len(), engine.active_panel());
        let mut last = Message::Done(panels[0], Ok(()));
        for (panel, path) in panels.into_iter().zip(paths) {
            let Some(path) = path else { continue };
            let shown = show(&engine, panel, path).await;
            last = report(last, shown);
        }
        last
    }))
}

#[cfg(test)]
#[path = "opened_tests.rs"]
mod tests;
