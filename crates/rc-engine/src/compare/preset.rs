//! The external compare tool presets (`compare.external_preset`): FileMerge, Kaleidoscope, Beyond
//! Compare, Araxis Merge and WinMerge, each a program of its own, found at set absolute places of
//! the platform - never through `PATH`, and on Windows never through a value the user's own
//! registry hive or environment holds. Nothing is looked up until [`locate`] runs, when a compare
//! starts; the arguments are argv elements, never shell text.

use std::{
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};

#[cfg(windows)]
mod windows;

/// The setting's value for "the program of `compare.external_tool`".
pub const CUSTOM: &str = "custom";

/// A tool the setting names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    FileMerge,
    Kaleidoscope,
    BeyondCompare,
    AraxisMerge,
    WinMerge,
}

impl Preset {
    /// The preset a stored value names; `None` for `custom` and anything unknown.
    pub fn from_setting(value: &str) -> Option<Self> {
        match value {
            "file_merge" => Some(Self::FileMerge),
            "kaleidoscope" => Some(Self::Kaleidoscope),
            "beyond_compare" => Some(Self::BeyondCompare),
            "araxis_merge" => Some(Self::AraxisMerge),
            "winmerge" => Some(Self::WinMerge),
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
            Self::WinMerge => "WinMerge",
        }
    }

    /// Whether the tool exists for `platform`: only those are offered in the settings window.
    pub const fn runs_on(self, platform: Platform) -> bool {
        match self {
            Self::FileMerge | Self::Kaleidoscope => matches!(platform, Platform::MacOs),
            Self::BeyondCompare => true,
            Self::AraxisMerge => matches!(platform, Platform::MacOs | Platform::Windows),
            Self::WinMerge => matches!(platform, Platform::Windows),
        }
    }

    /// Where the tool's program may be, in the order tried: set absolute places of the platform
    /// only, none for a tool it does not have. A Unix path is never tried on Windows, where it
    /// would be read on the current drive, in folders any user may make.
    fn candidates(self, places: &Places) -> Vec<PathBuf> {
        if !self.runs_on(places.platform) {
            return Vec::new();
        }
        match places.platform {
            Platform::MacOs => self.on_macos(places.home.as_deref()),
            Platform::Windows => self.on_windows(places),
            Platform::Linux => ["/usr/local/bin/bcomp", "/usr/bin/bcomp"]
                .map(PathBuf::from)
                .into(),
        }
    }

    fn on_macos(self, home: Option<&Path>) -> Vec<PathBuf> {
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
                let mut found = fixed(&["/usr/local/bin/bcomp", "/opt/homebrew/bin/bcomp"]);
                found.extend(
                    apps().map(|apps| apps.join("Beyond Compare.app/Contents/MacOS/bcomp")),
                );
                found
            }
            // `compare` in a bin folder is ImageMagick's: Araxis is taken from its bundle only.
            Self::AraxisMerge => apps()
                .map(|apps| apps.join("Araxis Merge.app/Contents/Utilities/compare"))
                .collect(),
            Self::WinMerge => Vec::new(),
        }
    }

    /// The vendors' own folders under Program Files; WinMerge's installer also writes where it
    /// went, for the whole machine.
    fn on_windows(self, places: &Places) -> Vec<PathBuf> {
        let under = |folders: &[&[&str]]| -> Vec<PathBuf> {
            folders
                .iter()
                .flat_map(|parts| {
                    let parts: PathBuf = parts.iter().collect();
                    places
                        .program_files
                        .iter()
                        .map(move |root| root.join(&parts))
                })
                .collect()
        };
        match self {
            Self::BeyondCompare => under(&[
                &["Beyond Compare 5", "BComp.exe"],
                &["Beyond Compare 4", "BComp.exe"],
            ]),
            Self::AraxisMerge => under(&[&["Araxis", "Araxis Merge", "Compare.exe"]]),
            Self::WinMerge => {
                let mut found = places.winmerge.clone();
                found.extend(under(&[&["WinMerge", "WinMergeU.exe"]]));
                found
            }
            Self::FileMerge | Self::Kaleidoscope => Vec::new(),
        }
    }
}

/// The system a tool is looked for on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Windows,
    MacOs,
    Linux,
}

impl Platform {
    /// The system this program runs on.
    pub const HERE: Self = if cfg!(windows) {
        Self::Windows
    } else if cfg!(target_os = "macos") {
        Self::MacOs
    } else {
        Self::Linux
    };
}

/// What the places of the tools are built from; read when a compare starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Places {
    pub platform: Platform,
    /// The user's home (macOS: its `Applications`).
    pub home: Option<PathBuf>,
    /// Windows' Program Files folders, as the machine's registry names them.
    pub program_files: Vec<PathBuf>,
    /// The program WinMerge's installer recorded for the whole machine.
    pub winmerge: Vec<PathBuf>,
}

impl Places {
    /// This system's places.
    pub fn here() -> Self {
        #[cfg(windows)]
        let (program_files, winmerge) = (windows::program_files(), windows::winmerge());
        #[cfg(not(windows))]
        let (program_files, winmerge) = (Vec::new(), Vec::new());
        Self {
            platform: Platform::HERE,
            home: home_dir(),
            program_files,
            winmerge,
        }
    }
}

/// The tool is not installed where it is looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotFound(pub Preset);

/// The program of `preset`: the first candidate of `places` that `exists` accepts. This is the
/// only place that asks `exists`.
///
/// # Errors
///
/// No candidate exists.
pub fn locate(
    preset: Preset,
    places: &Places,
    exists: impl Fn(&Path) -> bool,
) -> Result<PathBuf, NotFound> {
    preset
        .candidates(places)
        .into_iter()
        .find(|candidate| exists(candidate))
        .ok_or(NotFound(preset))
}

/// The user's home folder, when `HOME` names an absolute one.
fn home_dir() -> Option<PathBuf> {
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

/// The arguments of `preset` for the two files: `<left> <right>`, one argv element each, as every
/// vendor's command line takes them. WinMerge also gets `/e` (Esc closes it) and `/u` (the files,
/// often temporary copies, stay out of its recent list). No tool is known to take `--`, so a name
/// that starts with a dash (an option) or an at sign (Beyond Compare reads `@file` as a script)
/// goes as `./name` and stays a file.
pub fn arguments(preset: Preset, left: &Path, right: &Path) -> Vec<OsString> {
    let switches: &[&str] = match preset {
        Preset::WinMerge => &["/e", "/u"],
        _ => &[],
    };
    let files = [left, right].map(|file| safe(file.as_os_str()));
    switches.iter().map(OsString::from).chain(files).collect()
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
