use std::os::unix::fs::PermissionsExt;

use tempfile::TempDir;
use tokio::{io::AsyncReadExt, net::UnixListener};

use super::*;

/// A folder for this test, without links on the way.
fn folder() -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().canonicalize().expect("a path");
    (dir, path)
}

fn mode(path: &Path, mode: u32) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("permissions");
}

fn untrusted(result: Result<Trusted, Refused>, part: &str) {
    match result {
        Err(Refused::Untrusted(why)) => assert!(why.contains(part), "{why}"),
        other => panic!("not refused: {other:?}"),
    }
}

#[tokio::test]
async fn only_a_socket_nobody_else_can_replace_is_trusted() {
    let (_dir, root) = folder();
    let outer = root.join("outer");
    let inner = outer.join("inner");
    std::fs::create_dir_all(&inner).expect("folders");
    mode(&outer, 0o755);
    mode(&inner, 0o755);
    let path = inner.join("clamd.sock");
    let _listener = UnixListener::bind(&path).expect("binds");
    let base = Some(root.as_path());
    let me = own_user().expect("a user");

    let trusted = check(&path, base).await.expect("trusted");
    assert_eq!(trusted.path, path);
    assert_eq!(trusted.owner, me);

    // Also a folder further up, and one with the sticky bit, as /tmp has it.
    for open in [&inner, &outer] {
        for bits in [0o777, 0o1777] {
            mode(open, bits);
            untrusted(check(&path, base).await, "other users may write");
        }
        mode(open, 0o755);
    }
    check(&path, base).await.expect("trusted again");
}

fn link(target: impl AsRef<Path>, at: &Path) {
    std::os::unix::fs::symlink(target, at).expect("a link");
}

/// `<root>/run/clamd.sock` in a folder nobody else can write to.
fn private_socket(root: &Path) -> (PathBuf, UnixListener) {
    let run = root.join("run");
    std::fs::create_dir(&run).expect("folder");
    mode(&run, 0o755);
    let path = run.join("clamd.sock");
    let listener = UnixListener::bind(&path).expect("binds");
    (path, listener)
}

/// A link counts by the folder it lies in as well: where others may write, they may put another one
/// there. That holds for a link to the socket, to its folder, and for one behind another link.
#[tokio::test]
async fn a_link_in_an_open_folder_is_refused_wherever_it_leads() {
    let (_dir, root) = folder();
    let (path, _listener) = private_socket(&root);
    let open = root.join("open");
    std::fs::create_dir(&open).expect("folder");
    link(&path, &open.join("clamd.sock"));
    link(root.join("run"), &open.join("run"));
    link(open.join("clamd.sock"), &root.join("first.sock"));
    let ways = [
        open.join("clamd.sock"),
        open.join("run/clamd.sock"),
        open.join("../run/clamd.sock"),
        root.join("first.sock"),
    ];
    for bits in [0o777, 0o1777] {
        mode(&open, bits);
        for way in &ways {
            untrusted(check(way, Some(&root)).await, "other users may write");
        }
    }
    mode(&open, 0o755);
    for way in &ways {
        let trusted = check(way, Some(&root)).await.expect("trusted");
        assert_eq!(trusted.path, path, "{}", way.display());
    }
}

#[tokio::test]
async fn a_link_into_an_open_folder_is_refused() {
    let (_dir, root) = folder();
    let open = root.join("open");
    std::fs::create_dir(&open).expect("folder");
    let path = open.join("clamd.sock");
    let _listener = UnixListener::bind(&path).expect("binds");
    mode(&open, 0o777);
    let way = root.join("link.sock");
    link(&path, &way);
    untrusted(check(&way, Some(&root)).await, "other users may write");
}

/// As `/var/run`, a link to `/run`, and `/var` of a Mac, one to `private/var`.
#[tokio::test]
async fn the_systems_own_links_are_followed() {
    let (_dir, root) = folder();
    let (path, _listener) = private_socket(&root);
    let var = root.join("var");
    std::fs::create_dir(&var).expect("folder");
    mode(&var, 0o755);
    link("../run", &var.join("run"));
    link("var", &root.join("other"));
    for way in ["var/run/clamd.sock", "other/run/clamd.sock"] {
        let trusted = check(&root.join(way), Some(&root)).await.expect("trusted");
        assert_eq!(trusted.path, path, "{way}");
    }
    // The real ones, without a folder left out: only the socket is missing.
    let real = if cfg!(target_os = "macos") {
        "/var/empty/rcommander-none.sock"
    } else {
        "/var/run/rcommander-none.sock"
    };
    match check(Path::new(real), None).await {
        Err(Refused::Io(error)) => assert_eq!(error.kind(), io::ErrorKind::NotFound),
        other => panic!("not missing: {other:?}"),
    }
}

#[tokio::test]
async fn links_in_a_circle_end() {
    let (_dir, root) = folder();
    link("b.sock", &root.join("a.sock"));
    link("a.sock", &root.join("b.sock"));
    let way = root.join("a.sock");
    untrusted(check(&way, Some(&root)).await, "too many links");
}

#[tokio::test]
async fn an_open_connection_leads_to_the_checked_socket() {
    let (_dir, root) = folder();
    let (path, _listener) = private_socket(&root);
    open(&path, Some(&root)).await.expect("connected");
}

#[tokio::test]
async fn a_file_is_no_socket_and_nothing_is_nothing() {
    let (_dir, root) = folder();
    let file = root.join("clamd.sock");
    std::fs::write(&file, "").expect("writes");
    untrusted(check(&file, Some(&root)).await, "no socket is");
    let missing = root.join("missing");
    match check(&missing, Some(&root)).await {
        Err(Refused::Io(error)) => assert_eq!(error.kind(), io::ErrorKind::NotFound),
        other => panic!("not missing: {other:?}"),
    }
}

#[tokio::test]
async fn a_program_of_another_user_gets_no_byte() {
    let (_dir, root) = folder();
    let path = root.join("clamd.sock");
    let listener = UnixListener::bind(&path).expect("binds");
    let me = own_user().expect("a user");
    if me == ROOT {
        eprintln!("skipped: root is trusted behind every socket");
        return;
    }
    // The socket as if somebody else owned it: the listener, this user, is a stranger then.
    let socket = Trusted {
        path,
        owner: me + 1,
    };
    match connect(&socket).await {
        Err(Refused::Untrusted(why)) => assert!(why.contains("another user's program"), "{why}"),
        other => panic!("not refused: {other:?}"),
    }
    let (mut stream, _) = listener.accept().await.expect("accepts");
    let mut got = Vec::new();
    stream.read_to_end(&mut got).await.expect("reads");
    assert!(got.is_empty());
}

#[test]
fn a_group_may_write_only_when_it_is_the_administrators() {
    assert!(!others_write(0o755, 1000));
    assert!(others_write(0o775, 1000));
    assert!(!others_write(0o775, ROOT));
    assert!(others_write(0o757, ROOT));
    assert_eq!(others_write(0o775, MAC_ADMIN), !cfg!(target_os = "macos"));
}
