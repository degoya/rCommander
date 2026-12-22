//! Where Windows looks for a library this process loads by a bare name (RC-120-81): no longer in
//! the working directory, which is whatever folder the program was started from. The folder of
//! the program, the system's and `PATH` stay as they are, so the shell's extensions, the file
//! dialogs and the graphics drivers, which Windows loads by path or from the system's folders, are
//! found as before. The terminal's own loader looks in System32 alone (`vendor/shared_library`).

#![allow(
    unsafe_code,
    reason = "SetDllDirectoryW has no safe wrapper; one call with a constant"
)]

use windows_sys::{Win32::System::LibraryLoader::SetDllDirectoryW, w};

/// Takes the working directory out of the search, for the whole process and the programs it
/// starts, which inherit it. The first thing `main` does.
pub fn leave_out_working_directory() {
    // SAFETY: the argument is a NUL-terminated constant; the empty text is the documented way to
    // take the working directory out of the search.
    let done = unsafe { SetDllDirectoryW(w!("")) };
    if done == 0 {
        // Before the log is set up; the search is then as Windows has it.
        eprintln!(
            "rcommander: the library search could not be set: {}",
            std::io::Error::last_os_error()
        );
    }
}

#[cfg(test)]
#[path = "dll_search_tests.rs"]
mod tests;
