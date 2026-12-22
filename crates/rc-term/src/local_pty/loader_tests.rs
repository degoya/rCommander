//! The library loader portable-pty uses is the workspace's (`vendor/shared_library`, RC-120-81):
//! a stand-in library that Windows itself finds - beside the program or along `PATH` - is not
//! opened, so a terminal takes no library from there. With the original loader this fails.

#![allow(unsafe_code, reason = "a call through the loader under test")]

use std::path::{Path, PathBuf};

use shared_library::shared_library;

shared_library!(Version,
    pub fn GetFileVersionInfoSizeW(name: *const u16, handle: *mut u32) -> u32,
);

/// A copy of the system's version.dll under a name of its own, removed at the end.
struct StandIn(PathBuf);

impl StandIn {
    fn in_folder(folder: &Path, name: &str) -> Self {
        let system = std::env::var_os("SystemRoot").expect("SystemRoot");
        let library = PathBuf::from(system).join("System32").join("version.dll");
        let copy = folder.join(name);
        std::fs::copy(library, &copy).expect("copy");
        Self(copy)
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        // Still loaded where the original loader is in use: it stays then.
        let _ = std::fs::remove_file(&self.0);
    }
}

#[test]
fn a_library_beside_the_program_is_not_opened() {
    let program = std::env::current_exe().expect("this test binary");
    let folder = program.parent().expect("its folder");
    let name = format!("rc-term-stand-in-{}.dll", std::process::id());
    let _stand_in = StandIn::in_folder(folder, &name);
    assert!(Version::open(Path::new(&name)).is_err());
}

#[test]
fn only_a_plain_name_of_a_system_library_is_opened() {
    let version = Version::open(Path::new("version.dll")).expect("a library of System32");
    // SAFETY: a NUL-terminated name and a null handle, which the function allows.
    let size = unsafe { (version.GetFileVersionInfoSizeW)([0_u16].as_ptr(), std::ptr::null_mut()) };
    assert_eq!(size, 0, "no file, no version");

    let folder = tempfile::tempdir().expect("temp dir");
    let stand_in = StandIn::in_folder(folder.path(), "rc-term-stand-in.dll");
    assert!(Version::open(&stand_in.0).is_err(), "a path is no name");
}
