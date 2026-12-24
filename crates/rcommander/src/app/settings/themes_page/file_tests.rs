use std::{
    fs,
    io::{self, Write as _},
    path::Path,
};

use rc_engine::settings::themes::{BUILTIN_THEMES, Theme, ThemeAccent, parse_file};

use super::{Export, Exported, create, exported, own_colours, path_of, read, replace, write};

#[test]
fn the_field_names_an_absolute_file() {
    let root = if cfg!(windows) {
        "C:\\themes"
    } else {
        "/themes"
    };
    assert!(path_of("", false).is_none());
    assert!(path_of("night.rctheme", false).is_none(), "relative");
    assert!(path_of(&format!("{root}/a\u{7}.rctheme"), false).is_none());
    let export = path_of(&format!("{root}/night"), true).expect("a file");
    assert!(export.to_string_lossy().ends_with("night.rctheme"));
    let kept = path_of(&format!("{root}/night.RCTHEME"), true).expect("a file");
    assert!(kept.to_string_lossy().ends_with("night.RCTHEME"));
}

/// A built-in theme goes out with its colours as they are seen and reads back as an own theme;
/// Fluent leaves the colours made of the system's accent to it.
#[test]
fn a_builtin_is_written_with_its_colours() {
    let nord = BUILTIN_THEMES
        .iter()
        .find(|theme| theme.id == "nord-dark")
        .map(Theme::of_builtin)
        .expect("nord");
    let read = parse_file(&exported(&nord)).expect("reads");
    assert!(read.dark);
    assert_eq!(read.accent, ThemeAccent::Colour("#88c0d0".into()));
    assert_eq!(
        read.tokens.get("terminal.background").map(String::as_str),
        Some("#2e3440")
    );
    let fluent = BUILTIN_THEMES
        .iter()
        .find(|theme| theme.id == "fluent-light")
        .map(Theme::of_builtin)
        .expect("fluent");
    let (accent, tokens) = own_colours(&fluent);
    assert_eq!(accent, ThemeAccent::System);
    assert!(!tokens.contains_key("cursor_fill"));
    assert!(tokens.contains_key("window"));
}

/// The import: a file written reads back; one too large is refused before it is parsed.
#[tokio::test]
async fn a_file_is_written_and_read_back_and_a_large_one_refused() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("night.rctheme");
    let nord = BUILTIN_THEMES
        .iter()
        .find(|theme| theme.id == "nord-light")
        .map(Theme::of_builtin)
        .expect("nord");
    let export = Export {
        path: path.clone(),
        bytes: exported(&nord),
    };
    assert_eq!(
        write(export, false).await,
        Exported::Written(path.to_string_lossy().into_owned())
    );
    let theme = read(path).await.expect("read");
    assert!(!theme.dark);
    let large = dir.path().join("large.rctheme");
    std::fs::write(&large, vec![b' '; 64 * 1024 + 10]).expect("large");
    assert_eq!(read(large).await, Err("theme_file_too_large"));
    assert_eq!(
        read(Path::new("/no/such/file.rctheme").to_path_buf()).await,
        Err("theme_file_unreadable")
    );
}

/// The names in `dir`, sorted.
fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("the folder")
        .map(|entry| {
            let name = entry.expect("an entry").file_name();
            name.to_string_lossy().into_owned()
        })
        .collect();
    names.sort();
    names
}

/// A file that is there comes back untouched with what was to be written; only the answer
/// replaces it, and leaves nothing beside it (RC-130-55).
#[tokio::test]
async fn an_export_replaces_a_file_only_after_the_answer() {
    let dir = tempfile::tempdir().expect("temp dir");
    let export = Export {
        path: dir.path().join("night.rctheme"),
        bytes: b"new".to_vec(),
    };
    fs::write(&export.path, "old").expect("old");
    let answer = write(export.clone(), false).await;
    assert_eq!(answer, Exported::Exists(export.clone()));
    assert_eq!(fs::read(&export.path).expect("read"), b"old");

    let written = Exported::Written(export.path.to_string_lossy().into_owned());
    assert_eq!(write(export.clone(), true).await, written);
    assert_eq!(fs::read(&export.path).expect("read"), b"new");
    assert_eq!(names(dir.path()), ["night.rctheme"]);

    // Gone since the question: written all the same.
    fs::remove_file(&export.path).expect("removed");
    assert_eq!(write(export.clone(), true).await, written);
    assert_eq!(fs::read(&export.path).expect("read"), b"new");
}

/// A folder of the name is no file to ask about, before the answer or after it.
#[tokio::test]
async fn a_folder_in_the_file_s_place_is_an_error_not_a_question() {
    let dir = tempfile::tempdir().expect("temp dir");
    let export = Export {
        path: dir.path().join("night.rctheme"),
        bytes: b"new".to_vec(),
    };
    fs::create_dir(&export.path).expect("a folder");
    let refused = Exported::Failed("theme_file_unwritable");
    assert_eq!(write(export.clone(), false).await, refused);
    assert_eq!(write(export.clone(), true).await, refused);
    assert!(export.path.is_dir());
    assert_eq!(names(dir.path()), ["night.rctheme"]);
}

/// A write that breaks off half way leaves the old file whole, or no file where none was.
#[test]
fn a_failed_export_leaves_the_old_file() {
    let half = |file: &mut fs::File| {
        file.write_all(b"ha")?;
        Err(io::Error::other("the disk is full"))
    };
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("night.rctheme");
    create(&path, half).expect_err("full");
    assert!(names(dir.path()).is_empty(), "no half file");
    fs::write(&path, "old").expect("old");
    replace(&path, half).expect_err("full");
    assert_eq!(fs::read(&path).expect("read"), b"old");
    assert_eq!(names(dir.path()), ["night.rctheme"]);
}

/// A read-only file stays, as a write into it was refused before; the file behind a link is
/// replaced and the link stays.
#[cfg(unix)]
#[test]
fn a_read_only_file_and_a_link_stay_what_they_are() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("night.rctheme");
    let link = dir.path().join("link.rctheme");
    fs::write(&file, "old").expect("old");
    std::os::unix::fs::symlink(&file, &link).expect("link");
    let mode = |mode| fs::set_permissions(&file, fs::Permissions::from_mode(mode)).expect("mode");
    mode(0o444);
    let refused = replace(&file, |new| new.write_all(b"new")).expect_err("read-only");
    assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied);
    assert_eq!(fs::read(&file).expect("read"), b"old");
    mode(0o640);
    replace(&link, |new| new.write_all(b"new")).expect("replaced");
    assert!(link.is_symlink());
    assert_eq!(fs::read(&file).expect("read"), b"new");
    let kept = fs::metadata(&file).expect("the file").permissions().mode();
    assert_eq!(kept & 0o777, 0o640);
}
