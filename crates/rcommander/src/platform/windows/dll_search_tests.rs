//! A harmless stand-in library - a copy of a system one under a name of its own - in the working
//! directory or beside the program is found by its bare name before the search is set and not
//! after it. The search is the whole process's, so each case runs in a process of its own: this
//! test binary again, told by [`CASE`] what to do.

use std::{
    path::{Path, PathBuf},
    process::Command,
};

use rc_process::NoConsoleWindow as _;
use windows_sys::{Win32::System::LibraryLoader::LoadLibraryW, w};

use super::{FAILED, leave_out_working_directory, system_libraries_only};

const CASE: &str = "RC_DLL_SEARCH_CASE";
const FOUND: &str = "the stand-in was found";
const MISSED: &str = "the stand-in was not found";

/// The child's part; without [`CASE`] it is no child and has nothing to do.
#[test]
fn the_child_looks_for_the_stand_in() {
    let Ok(case) = std::env::var(CASE) else {
        return;
    };
    match case.as_str() {
        "left_out" => leave_out_working_directory(),
        "system_only" => system_libraries_only(),
        _ => {}
    }
    assert!(FAILED.get().is_none(), "{FAILED:?}");
    // SAFETY: a NUL-terminated constant; the library is a copy of the system's own version.dll.
    let module = unsafe { LoadLibraryW(w!("rc-stand-in.dll")) };
    println!("{}", if module.is_null() { MISSED } else { FOUND });
    // A library of the system's is there in every case.
    // SAFETY: a NUL-terminated constant naming a library of Windows.
    let system = unsafe { LoadLibraryW(w!("version.dll")) };
    assert!(!system.is_null(), "{case}: version.dll");
}

/// Puts the stand-in into `folder`.
fn stand_in(folder: &Path) {
    let system = std::env::var_os("SystemRoot").expect("SystemRoot");
    let library = PathBuf::from(system).join("System32").join("version.dll");
    std::fs::copy(library, folder.join("rc-stand-in.dll")).expect("copy");
}

/// What `program` says of the stand-in, started in the folder `at`.
fn ask(program: &Path, at: &Path, case: &str) -> String {
    let ran = Command::new(program)
        .args(["the_child_looks_for_the_stand_in", "--nocapture"])
        .env(CASE, case)
        .current_dir(at)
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
        first.trim_end().ends_with("system_libraries_only()"),
        "{first}"
    );
}

#[test]
fn a_library_in_the_working_directory_is_not_loaded() {
    let folder = tempfile::tempdir().expect("temp dir");
    stand_in(folder.path());
    let program = std::env::current_exe().expect("this test binary");
    let before = ask(&program, folder.path(), "as_windows_has_it");
    assert!(before.contains(FOUND), "the stand-in works: {before}");
    for case in ["left_out", "system_only"] {
        let after = ask(&program, folder.path(), case);
        assert!(after.contains(MISSED), "{case}: {after}");
    }
}

#[test]
fn a_library_beside_the_program_is_not_loaded() {
    let folder = tempfile::tempdir().expect("temp dir");
    stand_in(folder.path());
    let program = folder.path().join("program.exe");
    std::fs::copy(std::env::current_exe().expect("this test binary"), &program).expect("copy");
    let elsewhere = tempfile::tempdir().expect("temp dir");
    // The working directory left out alone does not help here.
    let before = ask(&program, elsewhere.path(), "left_out");
    assert!(before.contains(FOUND), "the stand-in works: {before}");
    let after = ask(&program, elsewhere.path(), "system_only");
    assert!(after.contains(MISSED), "{after}");
}
