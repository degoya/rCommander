//! The standard folders of the favorites column and the drive menu (`panels.favorites_places`):
//! the user's home and its well-known subfolders, each only when it exists, listed above the
//! drives. Taking one shows it in the panel, as taking a drive does. Pure data, tested without a
//! window; `favorites.rs` reads which folders exist.

use std::path::{Path, PathBuf};

use rc_engine::{Command, Drive, DriveGroup, PanelId};

/// One standard folder the column and the menu list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// What the row shows: the folder's own name.
    pub name: String,
    pub path: PathBuf,
    pub symbol: &'static str,
}

/// The standard folders of this platform under `home` for which `exists` holds; `located` names
/// where the system keeps a folder by its usual name (`Pictures`), `None` for `home/<name>`.
pub fn standard(
    home: &Path,
    located: impl Fn(&str) -> Option<PathBuf>,
    exists: impl Fn(&Path) -> bool,
) -> Vec<Place> {
    build(home, cfg!(target_os = "macos"), located, exists)
}

/// Where `dirs` keeps the folder of the usual name `name`: a localized one (`~/Bilder`) or one
/// moved elsewhere (a synced Desktop) is where the system says.
pub fn located(dirs: &directories::UserDirs, name: &str) -> Option<PathBuf> {
    let path = match name {
        "Desktop" => dirs.desktop_dir(),
        "Documents" => dirs.document_dir(),
        "Downloads" => dirs.download_dir(),
        "Pictures" => dirs.picture_dir(),
        "Music" => dirs.audio_dir(),
        "Videos" => dirs.video_dir(),
        _ => None,
    };
    path.map(Path::to_path_buf)
}

/// [`standard`] for the macOS list (`macos`, with /Applications) or the one of other systems; a
/// folder that is one listed before it (a Desktop that is the home folder) stands once.
fn build(
    home: &Path,
    macos: bool,
    located: impl Fn(&str) -> Option<PathBuf>,
    exists: impl Fn(&Path) -> bool,
) -> Vec<Place> {
    let mut wanted = vec![(home.to_path_buf(), "\u{1f3e0}")];
    let mut under_home = vec![
        ("Desktop", "\u{1f5a5}"),
        ("Documents", "\u{1f4c4}"),
        ("Downloads", "\u{2b07}"),
    ];
    if !macos {
        under_home.extend([
            ("Pictures", "\u{1f5bc}"),
            ("Music", "\u{266b}"),
            ("Videos", "\u{1f3ac}"),
        ]);
    }
    wanted.extend(
        under_home
            .into_iter()
            .map(|(name, symbol)| (located(name).unwrap_or_else(|| home.join(name)), symbol)),
    );
    if macos {
        wanted.push((PathBuf::from("/Applications"), "\u{1f4e6}"));
    }
    let mut seen = Vec::new();
    wanted.retain(|(path, _)| {
        let first = !seen.contains(path);
        seen.push(path.clone());
        first
    });
    wanted
        .into_iter()
        .filter(|(path, _)| exists(path))
        .filter_map(|(path, symbol)| {
            let name = path.file_name()?.to_string_lossy().into_owned();
            Some(Place { name, path, symbol })
        })
        .collect()
}

/// The commands that show `path` in `panel`, the active panel or not: the panel becomes active,
/// then, when it is not on this machine's disks (`local`), changes to the drive that holds the
/// path, as a click on that drive does, which leaves an archive or a server; then the folder is
/// shown. On Windows a path with a drive letter is local from anywhere, so the drive is not
/// changed. None when the panel is away from the disks and no drive holds the folder: a path
/// shown there would name a place of the archive or the server.
pub fn show(
    panel: PanelId,
    active: PanelId,
    path: &Path,
    local: bool,
    drives: &[Drive],
) -> Vec<Command> {
    let mut commands = Vec::with_capacity(3);
    if panel != active {
        commands.push(Command::SwitchActivePanel { panel: Some(panel) });
    }
    if !local && !cfg!(windows) {
        let Some(drive) = holding(path, drives) else {
            return Vec::new();
        };
        commands.push(Command::ChangeDrive {
            panel: Some(panel),
            drive: drive.id.clone(),
        });
    }
    commands.push(Command::Navigate {
        panel: Some(panel),
        path: path.to_string_lossy().into_owned(),
    });
    commands
}

/// The local drive whose mount point is the longest that holds `path`.
fn holding<'a>(path: &Path, drives: &'a [Drive]) -> Option<&'a Drive> {
    drives
        .iter()
        .filter(|drive| drive.group == DriveGroup::Drives && path.starts_with(&drive.id))
        .max_by_key(|drive| drive.id.len())
}

#[cfg(test)]
#[path = "places_tests.rs"]
mod tests;
