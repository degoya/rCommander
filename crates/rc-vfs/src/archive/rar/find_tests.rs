//! The finder against fake programs in a temporary folder: the setting first, then the program
//! folders, then the `PATH`; a folder that is not absolute and a file that cannot run are passed
//! over. Both systems' places are built here, whichever system runs the test.

use std::{
    collections::BTreeMap,
    ffi::OsString,
    path::{Path, PathBuf},
};

use super::{first, unix_places, windows_places};

/// A file at `path` that can run (on Unix: mode 0755).
fn program(path: &Path) -> PathBuf {
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("folder");
    std::fs::write(path, b"#!/bin/sh\n").expect("program");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("mode");
    }
    path.to_path_buf()
}

fn env(vars: &[(&str, OsString)]) -> impl Fn(&str) -> Option<OsString> + use<> {
    let vars: BTreeMap<String, OsString> = vars
        .iter()
        .map(|(name, value)| ((*name).to_owned(), value.clone()))
        .collect();
    move |name| vars.get(name).cloned()
}

fn path_of(dirs: &[&Path]) -> OsString {
    std::env::join_paths(dirs).expect("a PATH")
}

#[test]
fn the_chosen_program_comes_first() {
    let dir = tempfile::tempdir().expect("temp");
    let chosen = program(&dir.path().join("mine").join("unrar"));
    let on_path = program(&dir.path().join("bin").join("unrar"));
    let places = vec![on_path.clone()];
    assert_eq!(first(Some(chosen.as_path()), &places), Some(chosen));
    // A chosen file that is gone, or an empty setting, falls back to the search.
    let gone = dir.path().join("gone").join("unrar");
    assert_eq!(first(Some(gone.as_path()), &places), Some(on_path.clone()));
    assert_eq!(first(Some(Path::new("")), &places), Some(on_path.clone()));
    assert_eq!(first(None, &places), Some(on_path));
    assert_eq!(first(None, &[]), None, "nothing found");
}

#[test]
fn windows_looks_into_winrar_then_the_path() {
    let dir = tempfile::tempdir().expect("temp");
    let x64 = dir.path().join("Program Files");
    let x86 = dir.path().join("Program Files (x86)");
    let bin = dir.path().join("tools");
    let vars = env(&[
        ("ProgramFiles", x64.clone().into_os_string()),
        ("ProgramFiles(x86)", x86.clone().into_os_string()),
        ("PATH", path_of(&[Path::new("relative"), &bin])),
    ]);
    let places = windows_places(&vars);
    assert_eq!(
        places,
        [
            x64.join("WinRAR").join("UnRAR.exe"),
            x86.join("WinRAR").join("UnRAR.exe"),
            bin.join("unrar.exe"),
            bin.join("UnRAR.exe"),
        ],
        "a relative PATH folder is no place"
    );
    assert_eq!(first(None, &places), None);
    let on_path = program(&bin.join("unrar.exe"));
    assert_eq!(first(None, &places), Some(on_path));
    let winrar = program(&x86.join("WinRAR").join("UnRAR.exe"));
    assert_eq!(first(None, &places), Some(winrar), "WinRAR before the PATH");
}

#[test]
fn unix_looks_into_the_path_and_the_package_folders() {
    let dir = tempfile::tempdir().expect("temp");
    let bin = dir.path().join("bin");
    let places = unix_places(&env(&[("PATH", path_of(&[&bin]))]));
    assert_eq!(
        places,
        [
            bin.join("unrar"),
            PathBuf::from("/opt/homebrew/bin/unrar"),
            PathBuf::from("/usr/local/bin/unrar"),
        ],
        "the PATH's folders first"
    );
    // A package folder the PATH has already is asked once, where the PATH has it (an absolute
    // path only on Unix).
    #[cfg(unix)]
    {
        let vars = env(&[("PATH", path_of(&[&bin, Path::new("/usr/local/bin")]))]);
        assert_eq!(
            unix_places(&vars),
            [
                bin.join("unrar"),
                PathBuf::from("/usr/local/bin/unrar"),
                PathBuf::from("/opt/homebrew/bin/unrar"),
            ]
        );
    }
    let found = program(&bin.join("unrar"));
    assert_eq!(first(None, &places), Some(found));
    let without_path = unix_places(&env(&[]));
    assert_eq!(
        without_path,
        [
            PathBuf::from("/opt/homebrew/bin/unrar"),
            PathBuf::from("/usr/local/bin/unrar"),
        ]
    );
}

/// A folder, or on Unix a file without an execute bit, is no program.
#[test]
fn only_a_file_that_can_run_is_found() {
    let dir = tempfile::tempdir().expect("temp");
    let folder = dir.path().join("unrar");
    std::fs::create_dir_all(&folder).expect("folder");
    assert_eq!(first(Some(folder.as_path()), &[]), None);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let plain = dir.path().join("plain");
        std::fs::write(&plain, b"text").expect("file");
        std::fs::set_permissions(&plain, std::fs::Permissions::from_mode(0o644)).expect("mode");
        assert_eq!(first(Some(plain.as_path()), &[]), None);
    }
}
