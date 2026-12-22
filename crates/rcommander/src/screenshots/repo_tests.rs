use std::{ffi::OsStr, process::Stdio};

use super::{COMMITTED, Isolation, REPO, STAGED, UNTRACKED, command, make};

fn env<'a>(command: &'a std::process::Command, name: &str) -> Option<&'a OsStr> {
    command
        .get_envs()
        .find(|(key, _)| *key == OsStr::new(name))
        .and_then(|(_, value)| value)
}

/// Git sees none of the person's configuration: the profile's empty file instead of theirs, no
/// system file, the profile's empty hooks folder, no signing, and the demo's own author.
#[test]
fn git_runs_without_the_persons_configuration() {
    let profile = tempfile::tempdir().expect("temp dir");
    let isolation = Isolation::new(profile.path()).expect("isolation");
    let git = command(profile.path(), &isolation, &["status"]);
    assert_eq!(git.get_program(), "git");
    let config = profile.path().join("git").join("config");
    assert_eq!(env(&git, "GIT_CONFIG_GLOBAL"), Some(config.as_os_str()));
    assert_eq!(std::fs::read(&config).expect("config"), b"");
    assert_eq!(env(&git, "GIT_CONFIG_NOSYSTEM"), Some(OsStr::new("1")));
    assert_eq!(
        env(&git, "GIT_AUTHOR_EMAIL"),
        Some(OsStr::new("demo@example.com"))
    );
    let args: Vec<String> = git
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    assert!(args.iter().any(|arg| arg == "commit.gpgsign=false"));
    let hooks = profile.path().join("git").join("hooks");
    assert!(args.contains(&format!("core.hooksPath={}", hooks.display())));
    assert!(hooks.is_dir());
    assert_eq!(args.last().map(String::as_str), Some("status"));
}

/// With the system's git (skipped without one): one commit, then every kind of mark the panels
/// show - modified, added, untracked, ignored - on the branch `main`.
#[test]
fn the_repository_holds_every_kind_of_mark() {
    let runs = std::process::Command::new("git")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    if !runs {
        assert!(std::env::var_os("CI").is_none(), "CI needs git");
        eprintln!("no git here: the demo repository is not tried");
        return;
    }
    let root = tempfile::tempdir().expect("temp dir");
    let profile = tempfile::tempdir().expect("temp dir");
    let isolation = Isolation::new(profile.path()).expect("isolation");
    make(root.path(), &isolation).expect("the repository");
    let repo = root.path().join(REPO);
    for (name, _) in COMMITTED {
        assert!(repo.join(name).is_file(), "{name}");
    }
    let mut status = command(
        &repo,
        &isolation,
        &["status", "--porcelain=v1", "--branch", "--ignored"],
    );
    let output = status.stdout(Stdio::piped()).output().expect("git status");
    assert!(output.status.success());
    let said = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = said.lines().collect();
    assert_eq!(lines.first().copied(), Some("## main"), "{said}");
    for wanted in [
        " M config.toml".to_owned(),
        " M posts/2026-10-trip.md".to_owned(),
        format!("A  {}", STAGED.0),
        format!("?? {}", UNTRACKED.0),
        "!! public/".to_owned(),
    ] {
        assert!(lines.contains(&wanted.as_str()), "{wanted:?} in {said}");
    }
}
