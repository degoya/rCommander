//! Where Windows looks for a library this process loads by a bare name (RC-120-81): in System32
//! alone - not in the program's folder, not in the working directory, not in `PATH`. Every library
//! the program names itself lies there. The libraries of the import table are held to the same by
//! the linker (`/DEPENDENTLOADFLAG:0x800`, `build.rs`): they load before any code of ours runs.
//!
//! It holds for the whole process, for code that is not ours too. A graphics driver or a shell
//! extension is itself loaded by the full path in the registry, but a library it then loads by a
//! bare name is looked for in System32 alone: one that lies in its own folder is found only when it
//! names the path or asks for a search of its own (`LoadLibraryEx` with flags,
//! `AddDllDirectory`). `docs/architecture.md`, "Windows API crates", has it as a limit. A Total
//! Commander plugin runs in a process of its own (`rc-tc-host`), which this does not touch.

#![allow(
    unsafe_code,
    reason = "SetDllDirectoryW and SetDefaultDllDirectories have no safe wrapper; one call each \
              with a constant"
)]

use std::{io, sync::OnceLock};

use windows_sys::{
    Win32::System::LibraryLoader::{
        LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories, SetDllDirectoryW,
    },
    w,
};

/// Why the search could not be set, kept until the log is there ([`report`]).
static FAILED: OnceLock<(&'static str, io::Error)> = OnceLock::new();

/// Looks for libraries in System32 alone from here on. The first thing `main` does; a failure
/// leaves the search as Windows has it and the program starts all the same.
pub fn system_libraries_only() {
    leave_out_working_directory();
    // SAFETY: takes one flag by value and no pointer.
    let done = unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
    if done == 0 {
        let _ = FAILED.set(("SetDefaultDllDirectories", io::Error::last_os_error()));
    }
}

/// Takes the working directory out of the search, for the whole process and the programs it
/// starts, which inherit it - unlike the rest.
fn leave_out_working_directory() {
    // SAFETY: the argument is a NUL-terminated constant; the empty text is the documented way to
    // take the working directory out of the search.
    let done = unsafe { SetDllDirectoryW(w!("")) };
    if done == 0 {
        let _ = FAILED.set(("SetDllDirectoryW", io::Error::last_os_error()));
    }
}

/// Writes a failure of [`system_libraries_only`] to the log, once there is one.
pub fn report() {
    if let Some((call, error)) = FAILED.get() {
        tracing::warn!(call, %error, "libraries are looked for as Windows has it");
    }
}

#[cfg(test)]
#[path = "dll_search_tests.rs"]
mod tests;
