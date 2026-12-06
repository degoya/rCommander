//! The UnRAR program's cache and the check of `archive.unrar_path`.

use std::path::PathBuf;

use serde_json::Value;

use super::{UnrarDesk, check_path};
use crate::settings::{SettingPage, UNRAR_PATH_KEY, is_protected, setting};

#[test]
fn the_program_is_kept_per_setting_and_a_change_is_told() {
    let desk = UnrarDesk::default();
    assert_eq!(desk.cached(""), None, "nothing looked for yet");
    let first = Some(PathBuf::from("/usr/bin/unrar"));
    assert!(
        desk.keep(String::new(), first.clone()),
        "the first find is a change"
    );
    assert_eq!(desk.cached(""), Some(first.clone()));
    assert_eq!(
        desk.cached("/opt/unrar"),
        None,
        "another setting looks again"
    );
    assert!(
        !desk.keep("/usr/bin/unrar".to_owned(), first.clone()),
        "the same program"
    );
    assert!(desk.keep("/gone".to_owned(), None), "none any more");
    assert_eq!(desk.cached("/gone"), Some(None));
    assert_eq!(desk.program_now(), None, "the last find stands");
}

#[tokio::test]
async fn the_setting_takes_a_file_that_is_there_or_nothing() {
    let dir = tempfile::tempdir().expect("temp");
    let program = dir.path().join("unrar");
    std::fs::write(&program, b"program").expect("file");
    assert!(check_path(&Value::from("")).await.is_ok(), "empty: search");
    assert!(
        check_path(&Value::from(program.to_string_lossy().as_ref()))
            .await
            .is_ok()
    );
    for wrong in [
        dir.path().to_string_lossy().into_owned(),
        dir.path().join("gone").to_string_lossy().into_owned(),
    ] {
        let error = check_path(&Value::from(wrong.as_str()))
            .await
            .expect_err("no program file");
        assert_eq!(error.code(), "setting_invalid", "{wrong}");
    }
}

/// Only a person names the program: `settings.set` and the settings import refuse the key.
#[test]
fn the_program_is_a_persons_to_choose() {
    assert!(is_protected(UNRAR_PATH_KEY));
    let spec = setting(UNRAR_PATH_KEY).expect("in the schema");
    assert_eq!(
        spec.page,
        SettingPage::Programs,
        "beside the other programs"
    );
}
