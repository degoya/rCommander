use std::path::Path;

use rc_plugin_host::codes;
use rc_plugin_types::{Failure, FailureKind};
use rc_vfs::VfsError;

use super::{gone, tree_error, wire_path};

#[test]
fn a_failure_is_named_as_every_backend_names_it() {
    let at = Path::new("/a");
    let plain = [
        (FailureKind::NotFound, "not_found"),
        (FailureKind::Exists, "already_exists"),
        (FailureKind::AccessDenied, "permission_denied"),
        (FailureKind::NotSupported, "unsupported"),
        (FailureKind::Cancelled, "cancelled"),
        (FailureKind::Io, "plugin_failed"),
        (FailureKind::Other, "plugin_failed"),
    ];
    for (kind, code) in plain {
        assert_eq!(
            tree_error(&Failure::new(kind).into(), at).code(),
            code,
            "{kind:?}"
        );
    }
    let coded = |code| tree_error(&Failure::coded(FailureKind::Other, code).into(), at);
    assert_eq!(coded(codes::PLUGIN_CRASHED).code(), "plugin_crashed");
    assert_eq!(
        coded("drive.quota").code(),
        "plugin_failed",
        "its own words"
    );
    assert_eq!(tree_error(&gone().into(), at).code(), "plugin_tree_missing");
    for code in [codes::PLUGIN_HTTP_FAILED, codes::PLUGIN_HTTP_TIME_BUDGET] {
        assert!(
            matches!(coded(code), VfsError::Io { source, .. }
                if source.kind() == std::io::ErrorKind::NotConnected),
            "{code}: a lost connection a job waits for"
        );
    }
}

#[test]
fn a_path_goes_out_with_the_names_a_folder_can_hold() {
    assert_eq!(wire_path(Path::new("/")).expect("the top"), "/");
    assert_eq!(wire_path(Path::new("/a b/c")).expect("a path"), "/a b/c");
    for refused in ["", "a", "/a/../b", "/a\u{7}", "/C:x"] {
        let error = wire_path(Path::new(refused)).expect_err(refused);
        assert_eq!(error.code(), "invalid_path", "{refused:?}");
    }
    #[cfg(unix)]
    assert!(wire_path(Path::new("/a\\b")).is_err());
}
