//! The `.rctheme` files of the Themes tab (RC-100-50): the path the field names, the file read and
//! checked - at most `MAX_FILE_BYTES`, never more read - and a theme written, both off the window's
//! thread. An export never replaces a file by itself (RC-130-55): the file is made new, and one that
//! is there comes back as [`Exported::Exists`] for the tab's question, also when it appeared a
//! moment before. After the answer the new file is written whole beside the old one and takes its
//! place, so an export that fails leaves the old one as it was. A built-in theme is written with its colours as they are seen, so the file draws the
//! same on another installation.

use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{self, Write as _},
    path::{Path, PathBuf},
};

use rc_engine::settings::themes::{
    FILE_EXTENSION, ImportedTheme, MAX_FILE_BYTES, Theme, ThemeAccent, parse_file, write_file,
};
use tokio::io::AsyncReadExt as _;

use crate::{
    recover::LogPanic as _,
    theme::{
        self,
        themes::{flatten, hex_of},
    },
};

/// A theme on its way into a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Export {
    pub path: PathBuf,
    pub bytes: Vec<u8>,
}

/// What became of an [`Export`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Exported {
    /// The path written.
    Written(String),
    /// There is a file already; nothing was written.
    Exists(Export),
    /// The code of why not.
    Failed(&'static str),
}

/// The file the field names: an absolute path without control characters; for an export with
/// the ending `.rctheme` added where it has another. `None` for anything else.
pub fn path_of(text: &str, export: bool) -> Option<PathBuf> {
    let text = text.trim();
    let path = PathBuf::from(text);
    if text.is_empty() || text.chars().any(char::is_control) || !path.is_absolute() {
        return None;
    }
    let ends = path
        .extension()
        .is_some_and(|ending| ending.eq_ignore_ascii_case(FILE_EXTENSION));
    if !export || ends {
        return Some(path);
    }
    let mut named = path.into_os_string();
    named.push(".");
    named.push(FILE_EXTENSION);
    Some(PathBuf::from(named))
}

/// The theme in the file at `path`, checked whole; the code of why not otherwise.
pub async fn read(path: PathBuf) -> Result<ImportedTheme, &'static str> {
    let file = tokio::fs::File::open(&path)
        .await
        .map_err(|_| "theme_file_unreadable")?;
    let cap = u64::try_from(MAX_FILE_BYTES).unwrap_or(u64::MAX);
    let mut bytes = Vec::new();
    file.take(cap + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(|_| "theme_file_unreadable")?;
    parse_file(&bytes).map_err(|error| error.code())
}

/// `export` written: into a new file, or with `overwrite` - the person said so - in the place of
/// the one that is there.
pub async fn write(export: Export, overwrite: bool) -> Exported {
    let done = tokio::task::spawn_blocking(move || {
        let fill = |file: &mut File| file.write_all(&export.bytes);
        let written = if overwrite {
            replace(&export.path, fill)
        } else {
            create(&export.path, fill)
        };
        match written {
            Ok(()) => Exported::Written(export.path.to_string_lossy().into_owned()),
            // Only a file is asked about: a folder of the name cannot be replaced.
            Err(error)
                if !overwrite
                    && error.kind() == io::ErrorKind::AlreadyExists
                    && export.path.is_file() =>
            {
                Exported::Exists(export)
            }
            Err(error) => {
                tracing::warn!(%error, "a theme could not be exported");
                Exported::Failed("theme_file_unwritable")
            }
        }
    })
    .await
    .log_panic("app.theme_export");
    done.unwrap_or(Exported::Failed("theme_file_unwritable"))
}

/// `path` made new and filled by `fill`; a file there is an error and stays, a half-written new
/// one goes.
fn create(path: &Path, fill: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    let filled = fill(&mut file).and_then(|()| file.sync_all());
    drop(file);
    if filled.is_err() {
        let _ = fs::remove_file(path);
    }
    filled
}

/// The file at `path` replaced by one `fill` fills: written beside it under a name of its own,
/// then renamed over it. A link keeps its place and the file it names is replaced, with its
/// permissions kept; a read-only file stays, as a write into it would be refused.
fn replace(path: &Path, fill: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let rights = fs::metadata(&target).ok().map(|old| old.permissions());
    if rights.as_ref().is_some_and(fs::Permissions::readonly) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let part = target.with_file_name(format!(".{}.tmp", uuid::Uuid::now_v7()));
    create(&part, fill)?;
    let placed = rights
        .map_or(Ok(()), |rights| fs::set_permissions(&part, rights))
        .and_then(|()| fs::rename(&part, &target));
    if placed.is_err() {
        let _ = fs::remove_file(&part);
    }
    placed
}

/// The accent and the tokens of `theme` as an own theme keeps them: an own theme's as they are, a
/// built-in one's colours as they are seen - all but those made of the system's accent, where it
/// follows it. What Duplicate and Export write.
pub fn own_colours(theme: &Theme) -> (ThemeAccent, BTreeMap<String, String>) {
    if !theme.builtin {
        return (theme.accent.clone(), theme.tokens.clone());
    }
    let look = theme::themes::look(theme);
    let follows = theme::builtin::follows_system_accent(&theme.id);
    let accent = if follows {
        ThemeAccent::System
    } else {
        ThemeAccent::Colour(hex_of(look.accent))
    };
    (accent, flatten(look, follows))
}

/// `theme` as a file holds it; a built-in one under its name in the interface's language.
pub fn exported(theme: &Theme) -> Vec<u8> {
    let (accent, tokens) = own_colours(theme);
    let name = theme::builtin::name(&theme.id)
        .filter(|_| theme.builtin)
        .map_or_else(|| theme.name.clone(), str::to_owned);
    write_file(&Theme {
        name,
        accent,
        tokens,
        builtin: false,
        ..theme.clone()
    })
}

#[cfg(test)]
#[path = "file_tests.rs"]
mod tests;
