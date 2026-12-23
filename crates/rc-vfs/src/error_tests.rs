use std::io;

use super::VfsError;

fn mapped(kind: io::ErrorKind) -> VfsError {
    VfsError::from_io(io::Error::from(kind), "/x")
}

#[test]
fn io_kinds_map_to_their_variants_and_codes() {
    let cases = [
        (io::ErrorKind::NotFound, "not_found"),
        (io::ErrorKind::PermissionDenied, "permission_denied"),
        (io::ErrorKind::AlreadyExists, "already_exists"),
        (io::ErrorKind::NotADirectory, "not_a_directory"),
        (io::ErrorKind::IsADirectory, "is_a_directory"),
        (io::ErrorKind::DirectoryNotEmpty, "directory_not_empty"),
        (io::ErrorKind::Unsupported, "unsupported"),
        (io::ErrorKind::TimedOut, "io"),
    ];
    for (kind, code) in cases {
        assert_eq!(mapped(kind).code(), code, "{kind:?}");
    }
}

#[test]
fn the_message_names_the_path() {
    let error = mapped(io::ErrorKind::NotFound);
    assert_eq!(error.to_string(), "/x: not found");
}

#[test]
fn an_unmapped_error_keeps_its_source() {
    let error = VfsError::from_io(io::Error::other("disk on fire"), "/x");
    assert!(matches!(&error, VfsError::Io { source, .. } if source.to_string() == "disk on fire"));
    assert_eq!(error.code(), "io");
}

/// A stream reports its failure as an I/O error; mapped back, it keeps its code and path.
#[test]
fn a_wrapped_error_comes_back_intact() {
    let limit = VfsError::ArchiveLimit {
        path: "/inner/entry".into(),
        limit: "compression ratio",
    };
    let back = VfsError::from_io(limit.into_io(), "/outer");
    assert!(
        matches!(&back, VfsError::ArchiveLimit { path, limit } if path.as_path() == std::path::Path::new("/inner/entry") && *limit == "compression ratio"),
        "{back:?}"
    );
    let denied = VfsError::PermissionDenied { path: "/x".into() }.into_io();
    assert_eq!(denied.kind(), io::ErrorKind::PermissionDenied);
}

/// One error of every variant. The match stops compiling when a variant is added: give it a
/// sample here and its code in `ALL_CODES`.
fn one_of_each() -> Vec<VfsError> {
    let path = std::path::PathBuf::from("/x");
    let samples = vec![
        VfsError::NotFound { path: path.clone() },
        VfsError::PermissionDenied { path: path.clone() },
        VfsError::AlreadyExists { path: path.clone() },
        VfsError::NotADirectory { path: path.clone() },
        VfsError::IsADirectory { path: path.clone() },
        VfsError::DirectoryNotEmpty { path: path.clone() },
        VfsError::InvalidPath {
            path: path.clone(),
            reason: "test",
        },
        VfsError::Unsupported {
            path: path.clone(),
            operation: "test",
        },
        VfsError::Io {
            path: path.clone(),
            source: io::Error::other("test"),
        },
        VfsError::PasswordRequired { path: path.clone() },
        VfsError::ArchiveLimit {
            path: path.clone(),
            limit: "test",
        },
        VfsError::ArchiveDecoderMemory { path: path.clone() },
        VfsError::ArchiveDamaged {
            path: path.clone(),
            reason: "test".to_owned(),
        },
        VfsError::PasswordWrong { path: path.clone() },
        VfsError::SymlinkPrivilege { path: path.clone() },
        VfsError::TimedOut {
            path: path.clone(),
            seconds: 20,
        },
        VfsError::Cancelled { path: path.clone() },
        VfsError::DeviceUnavailable { path: path.clone() },
        VfsError::RarEncrypted { path: path.clone() },
        VfsError::RarReadOnly { path: path.clone() },
        VfsError::UnrarMissing { path: path.clone() },
        VfsError::Plugin {
            path,
            code: "plugin_crashed",
            said: None,
        },
    ];
    for sample in &samples {
        match sample {
            VfsError::NotFound { .. }
            | VfsError::PermissionDenied { .. }
            | VfsError::AlreadyExists { .. }
            | VfsError::NotADirectory { .. }
            | VfsError::IsADirectory { .. }
            | VfsError::DirectoryNotEmpty { .. }
            | VfsError::InvalidPath { .. }
            | VfsError::Unsupported { .. }
            | VfsError::Io { .. }
            | VfsError::PasswordRequired { .. }
            | VfsError::ArchiveLimit { .. }
            | VfsError::ArchiveDecoderMemory { .. }
            | VfsError::ArchiveDamaged { .. }
            | VfsError::PasswordWrong { .. }
            | VfsError::SymlinkPrivilege { .. }
            | VfsError::TimedOut { .. }
            | VfsError::Cancelled { .. }
            | VfsError::DeviceUnavailable { .. }
            | VfsError::RarEncrypted { .. }
            | VfsError::RarReadOnly { .. }
            | VfsError::UnrarMissing { .. }
            | VfsError::Plugin { .. } => {}
        }
    }
    samples
}

#[test]
fn all_codes_lists_every_code_once() {
    let codes: Vec<&str> = one_of_each()
        .iter()
        // A plugin's codes are the plugin host's.
        .filter(|error| !matches!(error, VfsError::Plugin { .. }))
        .map(VfsError::code)
        .collect();
    assert_eq!(codes, VfsError::ALL_CODES);
}

/// A time limit or a cancel reported by a stream comes back as itself, not as `io`.
#[test]
fn a_timeout_and_a_cancel_keep_their_codes_through_a_stream() {
    let timed_out = VfsError::TimedOut {
        path: "/share/a".into(),
        seconds: 20,
    }
    .into_io();
    assert_eq!(timed_out.kind(), io::ErrorKind::TimedOut);
    assert_eq!(
        VfsError::from_io(timed_out, "/other").code(),
        "drive_timed_out"
    );
    let cancelled = VfsError::Cancelled { path: "/x".into() }.into_io();
    assert_eq!(cancelled.kind(), io::ErrorKind::Interrupted);
    assert_eq!(VfsError::from_io(cancelled, "/x").code(), "cancelled");
    let shown = VfsError::TimedOut {
        path: "/share".into(),
        seconds: 20,
    };
    assert_eq!(shown.to_string(), "/share: no answer within 20 s");
}

/// A device that went away mid-transfer keeps its code through a stream (RC-100-61).
#[test]
fn an_unavailable_device_keeps_its_code_through_a_stream() {
    let gone = VfsError::DeviceUnavailable { path: "/x".into() }.into_io();
    assert_eq!(gone.kind(), io::ErrorKind::NotConnected);
    assert_eq!(VfsError::from_io(gone, "/y").code(), "device_unavailable");
}

#[test]
fn io_inner_finds_the_wrapped_failure_of_its_type_only() {
    #[derive(Debug, thiserror::Error)]
    #[error("session gone")]
    struct Gone;

    let wrapped = VfsError::Io {
        path: "/x".into(),
        source: io::Error::other(Gone),
    };
    assert!(wrapped.io_inner::<Gone>().is_some());
    assert!(wrapped.io_inner::<io::Error>().is_none());
    assert!(mapped(io::ErrorKind::NotFound).io_inner::<Gone>().is_none());
}

#[test]
fn a_plugins_words_go_with_its_name_and_survive_a_stream() {
    let error = VfsError::Plugin {
        path: "/a".into(),
        code: "permission_denied",
        said: Some(Box::new(crate::PluginWords {
            plugin: "Drive".to_owned(),
            text: "The object is archived".to_owned(),
        })),
    };
    assert_eq!(
        error.to_string(),
        "/a: the plugin's file system failed (permission_denied); the plugin \"Drive\" says: \
         \"The object is archived\""
    );
    let back = VfsError::from_io(error.into_io(), "/b");
    assert_eq!(back.code(), "permission_denied");
    assert_eq!(
        back.plugin_words().map(|said| said.text.as_str()),
        Some("The object is archived")
    );
}
