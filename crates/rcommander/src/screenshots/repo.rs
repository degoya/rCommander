//! The git repository of the demo tree (RC-100-97's scene `git-status`): [`REPO`], made with the
//! system's `git` - one commit on the branch `main`, then two changed files, a new one staged, one
//! git does not know and an ignored build folder, so the panels show every kind of mark.
//!
//! Git runs in the demo folder only and sees nothing of the person's: an empty global
//! configuration of the throwaway profile instead of theirs, no system one, hooks from an empty
//! folder, no signing, an author and dates of its own. Without a git the folder stays a plain
//! one and the scene shows no marks; the run goes on (`mod.rs`).

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use anyhow::{Context, Result, bail};
use rc_process::NoConsoleWindow;

/// The repository, below the demo folder.
pub const REPO: &str = "Projects/blog";

/// The files of the first commit, by path below [`REPO`].
pub const COMMITTED: &[(&str, &str)] = &[
    (".gitignore", "public/\n"),
    (
        "config.toml",
        "title = \"Demo blog\"\nbase_url = \"https://blog.example.com\"\n",
    ),
    ("index.md", "# Demo blog\n\nNotes from the demo folder.\n"),
    ("posts/2026-09-hello.md", "# Hello\n\nThe first post.\n"),
    ("posts/2026-10-trip.md", "# A trip\n\nPhotos follow.\n"),
];

/// Changed after the commit: git marks them modified, and `posts` gets a dot.
pub const CHANGED: &[(&str, &str)] = &[
    (
        "config.toml",
        "title = \"Demo blog\"\nbase_url = \"https://blog.example.com\"\npaginate = 10\n",
    ),
    (
        "posts/2026-10-trip.md",
        "# A trip\n\nPhotos follow - six of them.\n",
    ),
];

/// New and staged: added.
pub const STAGED: (&str, &str) = (
    "posts/2026-11-notes.md",
    "# Notes\n\nA draft for November.\n",
);

/// New and not staged: untracked.
pub const UNTRACKED: (&str, &str) = ("drafts.txt", "Ideas for the next posts.\n");

/// Below the ignored `public/`: dimmed.
pub const IGNORED: (&str, &str) = (
    "public/index.html",
    "<!doctype html>\n<title>Demo blog</title>\n",
);

/// The author and committer, and when they wrote (the demo files' first date).
const AUTHOR: (&str, &str) = ("Demo", "demo@example.com");
const DATE: &str = "Mon, 14 Sep 2026 09:20:00 +0000";

/// The longest part of git's complaint an error quotes.
const MAX_SAID: usize = 300;

/// What keeps the person's git configuration out: an empty file as the global one and an empty
/// folder as the hooks, both in the throwaway profile.
#[derive(Debug, Clone)]
pub struct Isolation {
    config: PathBuf,
    hooks: PathBuf,
}

impl Isolation {
    /// Makes the empty file and folder below `profile`.
    ///
    /// # Errors
    ///
    /// They cannot be made.
    pub fn new(profile: &Path) -> Result<Self> {
        let dir = profile.join("git");
        let hooks = dir.join("hooks");
        fs::create_dir_all(&hooks)
            .with_context(|| format!("{} cannot be made", hooks.display()))?;
        let config = dir.join("config");
        fs::write(&config, b"").with_context(|| format!("{} cannot be made", config.display()))?;
        Ok(Self { config, hooks })
    }
}

/// Writes [`REPO`] below `root` and makes it a repository with `git`.
///
/// # Errors
///
/// A file cannot be written, or git does not run or refuses a step.
pub fn make(root: &Path, isolation: &Isolation) -> Result<()> {
    let repo = root.join(REPO);
    write(&repo, COMMITTED)?;
    let git = |args: &[&str]| run(&mut command(&repo, isolation, args), args);
    git(&["init", "--quiet", "--initial-branch=main"])?;
    git(&["add", "--all"])?;
    git(&[
        "commit",
        "--quiet",
        "--no-verify",
        "--message",
        "First posts",
    ])?;
    write(&repo, CHANGED)?;
    write(&repo, &[STAGED, UNTRACKED, IGNORED])?;
    git(&["add", "--", STAGED.0])
}

/// `git <args>` in `dir`, shut off from the person's configuration by `isolation`.
#[must_use]
pub fn command(dir: &Path, isolation: &Isolation, args: &[&str]) -> Command {
    let mut command = Command::new("git");
    command
        .current_dir(dir)
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.autocrlf=false",
            "-c",
        ])
        .arg(format!("core.hooksPath={}", isolation.hooks.display()))
        .args(args)
        .env("GIT_CONFIG_GLOBAL", &isolation.config)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", AUTHOR.0)
        .env("GIT_AUTHOR_EMAIL", AUTHOR.1)
        .env("GIT_AUTHOR_DATE", DATE)
        .env("GIT_COMMITTER_NAME", AUTHOR.0)
        .env("GIT_COMMITTER_EMAIL", AUTHOR.1)
        .env("GIT_COMMITTER_DATE", DATE)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .no_console_window();
    command
}

/// Runs `command` to its end; `args` name it in an error.
fn run(command: &mut Command, args: &[&str]) -> Result<()> {
    let output = command
        .output()
        .with_context(|| format!("git {} does not start", args.join(" ")))?;
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr);
        let said: String = said.trim().chars().take(MAX_SAID).collect();
        bail!("git {} failed: {said}", args.join(" "));
    }
    Ok(())
}

fn write(repo: &Path, files: &[(&str, &str)]) -> Result<()> {
    for (name, text) in files {
        let path = repo.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("{} cannot be made", parent.display()))?;
        }
        fs::write(&path, text).with_context(|| format!("{} cannot be written", path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "repo_tests.rs"]
mod tests;
