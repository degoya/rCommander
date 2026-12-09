//! RC-110-58: macOS's launchd folders and the programs Windows installs per user are no target
//! of an MCP write, written in any case and as Windows opens them; folders that merely share a
//! name with them stay writable.

use std::path::PathBuf;

use super::protected_target;

const AUTOSTART: &str = "an autostart folder";
const PROGRAMS: &str = "a folder of installed programs";

fn path(parts: &[&str]) -> PathBuf {
    parts.iter().collect()
}

#[test]
fn launchd_folders_are_autostart_folders() {
    for parts in [
        &["Users", "bob", "Library", "LaunchAgents"][..],
        &["Users", "bob", "Library", "LaunchAgents", "com.evil.plist"],
        &["Users", "bob", "Library", "LaunchDaemons", "x.plist"],
        &["Library", "LaunchAgents", "com.evil.plist"],
        &["Library", "LaunchDaemons", "com.evil.plist"],
        &["users", "bob", "library", "launchagents", "x.plist"],
    ] {
        assert_eq!(protected_target(&path(parts)), Some(AUTOSTART), "{parts:?}");
    }
    for parts in [
        &["Users", "bob", "Library", "Preferences", "x.plist"][..],
        &["Users", "bob", "LaunchAgents", "x.plist"],
        &["Users", "bob", "Library", "LaunchAgents-backup", "x.plist"],
        &["Users", "bob", "Documents", "library", "notes.txt"],
    ] {
        assert_eq!(protected_target(&path(parts)), None, "{parts:?}");
    }
}

#[test]
fn programs_installed_per_user_are_protected() {
    for parts in [
        &["Users", "Bob", "AppData", "Local", "Programs"][..],
        &[
            "Users",
            "Bob",
            "AppData",
            "Local",
            "Programs",
            "Microsoft VS Code",
            "version.dll",
        ],
        &["users", "bob", "appdata", "local", "programs", "x", "y.exe"],
        // Windows opens `Programs.` as `Programs`.
        &["Users", "Bob", "AppData", "Local", "Programs.", "x.dll"],
    ] {
        assert_eq!(protected_target(&path(parts)), Some(PROGRAMS), "{parts:?}");
    }
    for parts in [
        &["Users", "Bob", "AppData", "Local", "Temp", "x.dll"][..],
        &["Users", "Bob", "AppData", "Roaming", "Programs", "x.dll"],
        &["Users", "Bob", "Documents", "Programs", "x.dll"],
        &["Program Files", "Tool", "x.dll"],
    ] {
        assert_eq!(protected_target(&path(parts)), None, "{parts:?}");
    }
}

/// RC-120-24: the update's own folders are the names `rc-update` guards, read from its list - a
/// name added there is protected here without a second list.
#[test]
fn every_name_the_update_guards_is_protected() {
    const UPDATE: &str = "an update's own folder";
    for name in rc_update::install::GUARDED_NAMES {
        let folder = format!("{name}0.36.0");
        let folder = if name.ends_with('-') {
            folder.as_str()
        } else {
            *name
        };
        assert_eq!(
            protected_target(&path(&["Tools", "rCommander", folder, "x.dll"])),
            Some(UPDATE),
            "{name}"
        );
        let upper = folder.to_uppercase();
        assert_eq!(
            protected_target(&path(&["Tools", "rCommander", upper.as_str()])),
            Some(UPDATE),
            "{upper}"
        );
    }
    for name in [".previously", "x.trash", ".update", ".failed"] {
        assert_eq!(protected_target(&path(&["Tools", name])), None, "{name}");
    }
}

/// RC-120-24: a path on another machine is never opened to see where it leads. On Unix `//x/y`
/// is this machine's `/x/y`, so a look at it would find it: none is taken.
#[cfg(unix)]
#[tokio::test]
async fn a_path_on_another_machine_is_never_resolved() {
    let dir = tempfile::tempdir().expect("temp dir");
    let here = rc_engine::VfsPath::local(dir.path());
    assert!(super::real_path(&here).await.is_some(), "resolved here");
    let there = rc_engine::VfsPath::local(format!("/{}", dir.path().display()));
    assert!(
        crate::guard::on_another_machine(&there.path),
        "{}",
        there.path.display()
    );
    assert_eq!(super::real_path(&there).await, None);
}
