//! Where Windows keeps programs, read from the machine's registry hive (`winreg`, no `unsafe`):
//! only an administrator writes there, unlike the user's hive and the environment.

use std::path::PathBuf;

use winreg::{
    RegKey,
    enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY},
};

const CURRENT_VERSION: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion";
const WINMERGE: &str = r"SOFTWARE\Thingamahoochie\WinMerge";

/// An absolute path of the machine's hive, in the 64-bit or the 32-bit view.
fn path(key: &str, value: &str, view: u32) -> Option<PathBuf> {
    let key = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(key, KEY_READ | view)
        .ok()?;
    let path: String = key.get_value(value).ok()?;
    Some(PathBuf::from(path)).filter(|path| path.is_absolute())
}

/// `Program Files`, then `Program Files (x86)`.
pub(super) fn program_files() -> Vec<PathBuf> {
    ["ProgramFilesDir", "ProgramFilesDir (x86)"]
        .into_iter()
        .filter_map(|value| path(CURRENT_VERSION, value, KEY_WOW64_64KEY))
        .collect()
}

/// The program a WinMerge installed for every user names (`Executable`).
pub(super) fn winmerge() -> Vec<PathBuf> {
    [KEY_WOW64_64KEY, KEY_WOW64_32KEY]
        .into_iter()
        .filter_map(|view| path(WINMERGE, "Executable", view))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_machine_names_its_program_files() {
        let roots = program_files();
        assert!(!roots.is_empty());
        assert!(roots.iter().all(|root| root.is_dir()), "{roots:?}");
    }
}
