//! RC-120-51: what follows `file://` as a local path - the hosts, the escapes undone once, the
//! refusals, and the Windows forms, read here on every platform (`read`'s `windows`).

use super::{local_path, place, read};

#[test]
fn only_the_scheme_at_the_start_makes_a_location() {
    for written in [
        "file:///tmp/x",
        "FILE:///tmp/x",
        "File://localhost/tmp/x",
        "file://",
    ] {
        assert!(local_path(written).is_some(), "{written}");
    }
    for written in [
        "/tmp/x",
        "docs/file:///tmp/x",
        "file:/tmp/x",
        "file:tmp",
        "sftp://box/tmp",
        "smb://nas/share",
        "",
    ] {
        assert!(local_path(written).is_none(), "{written}");
        assert!(place(written).is_none(), "{written}");
    }
}

#[test]
fn no_host_and_localhost_name_this_machine() {
    assert_eq!(read("/home/me/x", false), Ok("/home/me/x".to_owned()));
    assert_eq!(read("localhost/home/me", false), Ok("/home/me".to_owned()));
    assert_eq!(read("LocalHost/home/me", false), Ok("/home/me".to_owned()));
    assert_eq!(read("/", false), Ok("/".to_owned()));
}

#[test]
fn another_host_and_a_relative_path_are_refused() {
    for windows in [false, true] {
        for rest in [
            "nas/share/x",
            "127.0.0.1/tmp",
            "localhost.evil.example/tmp",
            "user@localhost/tmp",
            "localhost:80/tmp",
            // No path at all, and a relative one, which reads as a host.
            "",
            "localhost",
            "tmp",
            "tmp/x",
            "..",
        ] {
            assert!(read(rest, windows).is_err(), "{rest} (windows: {windows})");
        }
    }
}

#[test]
fn escapes_are_undone_exactly_once() {
    assert_eq!(read("/a%20b", false), Ok("/a b".to_owned()));
    assert_eq!(read("/%2541", false), Ok("/%41".to_owned()));
    assert_eq!(read("/%252E%252E/x", false), Ok("/%2E%2E/x".to_owned()));
    assert_eq!(
        read("/%2E%2E/%2e%2e/etc", false),
        Ok("/../../etc".to_owned())
    );
    assert_eq!(read("/a%2Fb", false), Ok("/a/b".to_owned()));
    assert_eq!(read("/%C3%A4", false), Ok("/\u{e4}".to_owned()));
    // A `%` that starts no escape stays.
    assert_eq!(read("/100%", false), Ok("/100%".to_owned()));
    assert_eq!(read("/%zz", false), Ok("/%zz".to_owned()));
    // The host is not unescaped into `localhost`.
    assert!(read("%6Cocalhost/tmp", false).is_err());
}

#[test]
fn what_is_no_text_a_nul_and_a_raw_query_or_fragment_are_refused() {
    for rest in [
        "/a%FFb",
        "/%C3",
        "/a%00b",
        "/a?b",
        "/a#b",
        "/a?",
        "localhost/x#top",
    ] {
        assert!(read(rest, false).is_err(), "{rest}");
    }
    assert_eq!(read("/a%3Fb%23c", false), Ok("/a?b#c".to_owned()));
}

/// Windows (`windows`): the slash before a drive falls, a share stays a share, and a path
/// without either is not absolute - it would stay on the panel's drive or in its archive.
#[test]
fn on_windows_a_location_names_a_drive_or_a_share() {
    assert_eq!(read("/C:/data", true), Ok("C:/data".to_owned()));
    assert_eq!(read("localhost/C:/data", true), Ok("C:/data".to_owned()));
    assert_eq!(read("/c:%5Cdata%5Cx", true), Ok(r"c:\data\x".to_owned()));
    assert_eq!(read("/C:/", true), Ok("C:/".to_owned()));
    assert_eq!(read("//nas/share/x", true), Ok("//nas/share/x".to_owned()));
    assert_eq!(
        read("/%5C%5Cnas%5Cshare", true),
        Ok(r"\\nas\share".to_owned())
    );
    assert_eq!(read("///nas/share", true), Ok("//nas/share".to_owned()));
    for rest in ["/data", "/", "/C:", "/C:data", "/CD:/x", "/1:/x"] {
        assert!(read(rest, true).is_err(), "{rest}");
    }
}

/// A share behind the scheme is a share to whoever judges the path: nothing here hides it.
#[test]
fn a_share_behind_the_scheme_reads_as_a_share() {
    for (rest, windows) in [
        ("//nas/share/x", false),
        ("//nas/share/x", true),
        ("/%5C%5Cnas%5Cshare%5Cx", false),
        ("/%5C%5Cnas%5Cshare%5Cx", true),
        ("/%2F%2Fnas/share", false),
        ("/%2F%2Fnas/share", true),
    ] {
        let path = read(rest, windows).expect("read");
        assert_eq!(
            rc_vfs::network_path(&path),
            Some(rc_vfs::NetworkPath::Share(r"\\nas\share".to_owned())),
            "{rest} (windows: {windows}) is {path}"
        );
    }
}

#[cfg(unix)]
#[test]
fn the_place_is_local_and_folded() {
    use std::path::PathBuf;

    use rc_vfs::BackendId;

    let place_of = |written: &str| place(written).expect("a location").expect("read");
    let folded = place_of("file:///a/b/../c/./d");
    assert_eq!(folded.backend, BackendId::Local);
    assert_eq!(folded.path, PathBuf::from("/a/c/d"));
    assert_eq!(
        place_of("file://localhost/a/%2E%2E/..").path,
        PathBuf::from("/")
    );
    assert!(place("file://nas/share").expect("a location").is_err());
}

#[cfg(windows)]
#[test]
fn the_place_is_local_and_folded() {
    use std::path::PathBuf;

    use rc_vfs::BackendId;

    let place_of = |written: &str| place(written).expect("a location").expect("read");
    let folded = place_of("file:///C:/data/../x");
    assert_eq!(folded.backend, BackendId::Local);
    assert_eq!(folded.path, PathBuf::from(r"C:\x"));
    assert_eq!(
        place_of("file:////nas/share/in").path,
        PathBuf::from(r"\\nas\share\in")
    );
    assert!(place("file:///data").expect("a location").is_err());
}
