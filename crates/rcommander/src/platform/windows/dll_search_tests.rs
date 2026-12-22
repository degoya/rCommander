//! A harmless stand-in library - a copy of a system one under a name of its own - in the working
//! directory is found by its bare name before [`leave_out_working_directory`] and not after it.
//! The search is the whole process's, so each case runs in a process of its own: this test binary
//! again, told by [`CASE`] what to do.

use std::{path::PathBuf, process::Command};

use rc_process::NoConsoleWindow as _;
use windows_sys::{Win32::System::LibraryLoader::LoadLibraryW, w};

use super::leave_out_working_directory;

const CASE: &str = "RC_DLL_SEARCH_CASE";
const FOUND: &str = "the stand-in was found";
const MISSED: &str = "the stand-in was not found";

/// The child's part; without [`CASE`] it is no child and has nothing to do.
#[test]
fn the_child_looks_for_the_stand_in() {
    let Ok(case) = std::env::var(CASE) else {
        return;
    };
    if case == "left_out" {
        leave_out_working_directory();
    }
    // SAFETY: a NUL-terminated constant; the library is a copy of the system's own version.dll.
    let module = unsafe { LoadLibraryW(w!("rc-stand-in.dll")) };
    println!("{}", if module.is_null() { MISSED } else { FOUND });
}

fn child(case: &str) -> String {
    let folder = tempfile::tempdir().expect("temp dir");
    let system = std::env::var_os("SystemRoot").expect("SystemRoot");
    let library = PathBuf::from(system).join("System32").join("version.dll");
    std::fs::copy(library, folder.path().join("rc-stand-in.dll")).expect("copy");
    let ran = Command::new(std::env::current_exe().expect("this test binary"))
        .args(["the_child_looks_for_the_stand_in", "--nocapture"])
        .env(CASE, case)
        .current_dir(folder.path())
        .no_console_window()
        .output()
        .expect("the child runs");
    let said = String::from_utf8_lossy(&ran.stdout).into_owned();
    assert!(ran.status.success(), "{said}");
    said
}

/// Without the call in `main` nothing of the above holds for the program.
#[test]
fn main_calls_it_first() {
    let main = include_str!("../../main.rs");
    let body = main.split("fn main() -> ExitCode {").nth(1).expect("main");
    let first = body.split(';').next().expect("a statement");
    assert!(
        first.trim_end().ends_with("leave_out_working_directory()"),
        "{first}"
    );
}

#[test]
fn a_library_in_the_working_directory_is_not_loaded() {
    let before = child("as_windows_has_it");
    assert!(before.contains(FOUND), "the stand-in works: {before}");
    let after = child("left_out");
    assert!(after.contains(MISSED), "{after}");
}
