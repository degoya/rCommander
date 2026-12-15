//! The external compare tool presets (`compare.external_preset`): FileMerge, Kaleidoscope, Beyond
//! Compare and Araxis Merge, each a command line of its own, found at set absolute places (never
//! through `PATH`; macOS and Linux locations only, Windows uses `custom`). Nothing is looked up
//! until [`locate`] runs, when a compare starts; the arguments are argv elements, never shell text.

use std::{
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};

/// The setting's value for "the program of `compare.external_tool`".
pub const CUSTOM: &str = "custom";

/// A tool the setting names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    FileMerge,
    Kaleidoscope,
    BeyondCompare,
    AraxisMerge,
}

impl Preset {
    /// The preset a stored value names; `None` for `custom` and anything unknown.
    pub fn from_setting(value: &str) -> Option<Self> {
        match value {
            "file_merge" => Some(Self::FileMerge),
            "kaleidoscope" => Some(Self::Kaleidoscope),
            "beyond_compare" => Some(Self::BeyondCompare),
            "araxis_merge" => Some(Self::AraxisMerge),
            _ => None,
        }
    }

    /// The tool's name as a person knows it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::FileMerge => "FileMerge",
            Self::Kaleidoscope => "Kaleidoscope",
            Self::BeyondCompare => "Beyond Compare",
            Self::AraxisMerge => "Araxis Merge",
        }
    }

    /// Where the tool's command line program may be, in the order tried: set absolute places
    /// only; the candidates are never searched through `PATH`.
    fn candidates(self, home: Option<&Path>) -> Vec<PathBuf> {
        let fixed = |names: &[&str]| names.iter().map(PathBuf::from).collect::<Vec<_>>();
        // `Applications` in the system and in the user's home.
        let apps = || {
            [PathBuf::from("/Applications")]
                .into_iter()
                .chain(home.map(|home| home.join("Applications")))
        };
        match self {
            Self::FileMerge => fixed(&["/usr/bin/opendiff"]),
            Self::Kaleidoscope => {
                // The bundle's tool has sat in `MacOS` and in `Resources/bin`: both are tried.
                let mut found = fixed(&["/usr/local/bin/ksdiff", "/opt/homebrew/bin/ksdiff"]);
                for apps in apps() {
                    let app = apps.join("Kaleidoscope.app/Contents");
                    found.push(app.join("MacOS/ksdiff"));
                    found.push(app.join("Resources/bin/ksdiff"));
                }
                found
            }
            Self::BeyondCompare => {
                let mut found = fixed(&[
                    "/usr/local/bin/bcomp",
                    "/opt/homebrew/bin/bcomp",
                    "/usr/bin/bcomp",
                ]);
                found.extend(
                    apps().map(|apps| apps.join("Beyond Compare.app/Contents/MacOS/bcomp")),
                );
                found
            }
            // `compare` in a bin folder is ImageMagick's: Araxis is taken from its bundle only.
            Self::AraxisMerge => apps()
                .map(|apps| apps.join("Araxis Merge.app/Contents/Utilities/compare"))
                .collect(),
        }
    }
}

/// The tool is not installed where it is looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotFound(pub Preset);

/// The program of `preset`: the first candidate `exists` accepts; `home` adds the user's
/// `Applications` folder. This is the only place that asks `exists`.
///
/// # Errors
///
/// No candidate exists.
pub fn locate(
    preset: Preset,
    home: Option<&Path>,
    exists: impl Fn(&Path) -> bool,
) -> Result<PathBuf, NotFound> {
    preset
        .candidates(home)
        .into_iter()
        .find(|candidate| exists(candidate))
        .ok_or(NotFound(preset))
}

/// The user's home folder, when `HOME` names an absolute one.
pub fn home_dir() -> Option<PathBuf> {
    absolute_home(std::env::var_os("HOME"))
}

fn absolute_home(home: Option<OsString>) -> Option<PathBuf> {
    home.map(PathBuf::from).filter(|home| home.is_absolute())
}

/// A program file: a regular file a person may run, so a candidate that is not one does not hide
/// a later one.
pub fn is_runnable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    let runnable = {
        use std::os::unix::fs::PermissionsExt as _;
        meta.permissions().mode() & 0o111 != 0
    };
    #[cfg(not(unix))]
    let runnable = true;
    meta.is_file() && runnable
}

/// The arguments for the two files: `<left> <right>`, one argv element each. No preset tool is
/// known to take `--`, so a name that starts with a dash (an option) or an at sign (Beyond Compare
/// reads `@file` as a script) goes as `./name` and stays a file.
pub fn arguments(left: &Path, right: &Path) -> Vec<OsString> {
    [left, right].map(|file| safe(file.as_os_str())).into()
}

fn safe(name: &OsStr) -> OsString {
    if name.to_string_lossy().starts_with(['-', '@']) {
        let mut safe = OsString::from("./");
        safe.push(name);
        safe
    } else {
        name.to_owned()
    }
}

#[cfg(test)]
#[path = "preset_tests.rs"]
mod tests;
