use std::{ffi::OsString, path::Path};

use rc_engine::file_url;

use rc_engine::PanelId;

use super::{location, panels_for, pick, report, target};
use crate::app::Message;

fn args(texts: &[&str]) -> Vec<OsString> {
    texts.iter().map(OsString::from).collect()
}

/// The path a location names, read back by the engine's own parser.
fn read_back(location: &str) -> std::path::PathBuf {
    file_url::local_path(location)
        .expect("a file location")
        .expect("a valid one")
        .into()
}

#[test]
fn a_location_reads_back_as_the_path() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let odd = dir.path().join("a b#c%d?e");
    let written = location(&odd).expect("a UTF-8 path");
    assert!(written.starts_with("file://"), "{written}");
    assert!(!written.contains([' ', '#', '?']), "{written}");
    assert_eq!(read_back(&written), odd);
}

#[test]
fn a_folder_is_shown_without_a_cursor() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let shown = target(dir.path()).expect("a target");
    assert_eq!(shown.select, None);
    assert_eq!(read_back(&shown.folder), dir.path());
}

#[test]
fn a_file_is_selected_in_its_folder() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let file = dir.path().join("a.jpg");
    std::fs::write(&file, "x").expect("write");
    let shown = target(&file).expect("a target");
    assert_eq!(shown.select.as_deref(), Some("a.jpg"));
    assert_eq!(read_back(&shown.folder), dir.path());
}

#[test]
fn a_missing_path_shows_nothing() {
    let dir = tempfile::tempdir().expect("a temp dir");
    assert_eq!(target(&dir.path().join("gone")), None);
}

#[cfg(unix)]
#[test]
fn a_link_to_a_folder_is_shown_as_written_and_a_broken_link_is_selected() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let folder = dir.path().join("folder");
    std::fs::create_dir(&folder).expect("mkdir");
    let to_folder = dir.path().join("to_folder");
    std::os::unix::fs::symlink(&folder, &to_folder).expect("link");
    let shown = target(&to_folder).expect("a target");
    assert_eq!(shown.select, None);
    assert_eq!(read_back(&shown.folder), to_folder);
    let broken = dir.path().join("broken");
    std::os::unix::fs::symlink(dir.path().join("nowhere"), &broken).expect("link");
    let shown = target(&broken).expect("a target");
    assert_eq!(shown.select.as_deref(), Some("broken"));
    assert_eq!(read_back(&shown.folder), dir.path());
}

#[cfg(unix)]
#[test]
fn a_backslash_in_a_name_is_kept_on_unix() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let odd = dir.path().join("a\\b");
    let written = location(&odd).expect("a UTF-8 path");
    assert!(written.ends_with("a%5Cb"), "{written}");
    assert_eq!(read_back(&written), odd);
}

#[cfg(unix)]
#[test]
fn dot_dot_after_a_link_is_resolved_through_the_link() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let real = dir.path().join("real");
    std::fs::create_dir_all(real.join("deep")).expect("mkdir");
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(real.join("deep"), &link).expect("link");
    let shown = target(&link.join("..")).expect("a target");
    assert_eq!(
        read_back(&shown.folder),
        std::fs::canonicalize(&real).expect("real")
    );
}

#[test]
fn a_relative_path_is_made_absolute() {
    let picked = pick(args(&["some/folder"]))[0].clone().expect("a path");
    assert!(picked.is_absolute(), "{picked:?}");
    assert!(picked.ends_with(Path::new("some").join("folder")));
}

#[test]
fn an_empty_argument_keeps_its_place_and_only_two_paths_count() {
    assert!(pick(args(&[])).is_empty());
    assert_eq!(pick(args(&[""])), [None]);
    let dir = tempfile::tempdir().expect("a temp dir");
    let [first, second, third] = ["first", "second", "third"].map(|name| dir.path().join(name));
    let picked = pick(vec![
        first.clone().into_os_string(),
        second.clone().into_os_string(),
        third.into_os_string(),
    ]);
    assert_eq!(picked, [Some(first), Some(second.clone())]);
    let picked = pick(vec![OsString::new(), second.clone().into_os_string()]);
    assert_eq!(picked, [None, Some(second)]);
}

#[test]
fn one_path_goes_to_the_active_panel_and_two_to_left_and_right() {
    for active in PanelId::BOTH {
        assert_eq!(panels_for(1, active), [active]);
        assert_eq!(panels_for(2, active), [PanelId::Left, PanelId::Right]);
    }
}

#[test]
fn the_first_failure_is_the_one_reported() {
    let ok = || Message::Done(PanelId::Left, Ok(()));
    let failed = || Message::Done(PanelId::Left, Err("not_found"));
    assert!(matches!(report(ok(), failed()), Message::Done(_, Err(_))));
    assert!(matches!(report(failed(), ok()), Message::Done(_, Err(_))));
    assert!(matches!(report(ok(), ok()), Message::Done(_, Ok(()))));
}

#[test]
fn an_unreadable_first_path_does_not_move_the_second_to_the_left() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let right = dir.path().join("right");
    let picked = pick(vec!["file:///a?b".into(), right.clone().into_os_string()]);
    assert_eq!(picked, [None, Some(right)]);
}

#[test]
fn a_dash_led_name_is_a_path() {
    let picked = pick(args(&["-draft"]))[0].clone().expect("a path");
    assert!(picked.ends_with("-draft"), "{picked:?}");
}

#[test]
fn a_file_address_is_read_by_the_engine_and_a_bad_one_is_no_path() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let odd = dir.path().join("a b");
    let written = location(&odd).expect("a UTF-8 path");
    assert_eq!(pick(vec![written.into()]), [Some(odd)]);
    assert_eq!(pick(args(&["file://server/share"])), [None]);
    assert_eq!(pick(args(&["file:///a?b"])), [None]);
}

#[test]
fn a_verbatim_prefix_is_dropped() {
    use super::without_verbatim as strip_verbatim;
    assert_eq!(strip_verbatim(r"\\?\C:\data"), r"C:\data");
    assert_eq!(strip_verbatim(r"\\?\UNC\srv\share\x"), r"\\srv\share\x");
    assert_eq!(strip_verbatim("/usr/lib"), "/usr/lib");
    assert_eq!(strip_verbatim(r"C:\data"), r"C:\data");
}

/// What Windows makes of a quoted folder with a backslash at its end (`rcommander "C:\\Left\\"`),
/// alone and with a second path behind it.
#[test]
fn a_quote_left_by_a_last_backslash_ends_its_path() {
    let cases: &[(&[&str], &[&str])] = &[
        (&["C:\\Program Files\""], &[r"C:\Program Files\"]),
        (&["C:\""], &[r"C:\"]),
        (&["C:\\"], &[r"C:\"]),
        (&["C:"], &[r"C:\"]),
        (&["\\\\nas\\share\""], &[r"\\nas\share\"]),
        (&["C:\\Left\" D:\\Right"], &[r"C:\Left\", r"D:\Right"]),
        (&["C:\\Left\" D:\\Right\""], &[r"C:\Left\", r"D:\Right\"]),
        (&["", r"D:\Right"], &["", r"D:\Right"]),
        (&[r"C:\a b", r"D:\c"], &[r"C:\a b", r"D:\c"]),
    ];
    for (written, paths) in cases {
        assert_eq!(super::mended(args(written)), args(paths), "{written:?}");
    }
}

/// A mapped drive or a `subst` stays the path that was typed; nothing resolves it.
#[cfg(windows)]
#[tokio::test]
async fn a_windows_path_stays_as_written() {
    use rc_vfs::{LinkKind, LocalFs, Vfs as _};

    let dir = tempfile::tempdir().expect("a temp dir");
    let folder = dir.path().join("folder");
    let link = dir.path().join("link");
    std::fs::create_dir(&folder).expect("mkdir");
    LocalFs::new()
        .create_link(&link, &folder, LinkKind::Junction)
        .await
        .expect("a junction");
    let shown = target(&link).expect("a target");
    assert_eq!(read_back(&shown.folder), link);
    let picked = pick(vec![link.join("..").into_os_string()]);
    assert_eq!(picked, [Some(dir.path().to_path_buf())]);
}

/// A share is a `file://` location too, so a panel on a server or in an archive reads it here.
#[cfg(windows)]
#[test]
fn a_share_is_this_machines_wherever_the_panel_is() {
    let written = location(Path::new(r"\\nas\share\a b")).expect("a location");
    assert_eq!(written, "file:///%5C%5Cnas%5Cshare%5Ca%20b");
    let place = file_url::place(&written)
        .expect("a location")
        .expect("read");
    assert_eq!(place.backend, rc_engine::BackendId::Local);
    assert_eq!(place.path, Path::new(r"\\nas\share\a b"));
}
