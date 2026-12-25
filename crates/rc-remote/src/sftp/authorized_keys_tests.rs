//! What counts as the key's line, and - on Unix, whose disk has owners, rights and links - the
//! append against the in-process server: a missing and an existing file, the line that is there,
//! every stop, a write that breaks off and the attempt after it.

use super::*;

const LINE: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOwnKey rCommander 2026-12-25";
const KEY: (&str, &str) = ("ssh-ed25519", "AAAAC3NzaC1lZDI1NTE5AAAAIOwnKey");

#[test]
fn a_line_is_one_line_of_plain_text_with_a_type_and_a_key() {
    assert_eq!(key_of(LINE).expect("a line"), KEY);
    for bad in [
        "",
        "ssh-ed25519",
        " ssh-ed25519 AAAA",
        "ssh-ed25519 AAAA one\nssh-ed25519 BBBB two",
        "ssh-ed25519 AAAA caf\u{e9}",
        "ssh-ed25519 AAAA tab\there",
    ] {
        assert!(key_of(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn the_key_is_found_whatever_its_options_and_its_comment() {
    let (kind, key) = KEY;
    for there in [
        format!("{kind} {key}"),
        format!("{kind} {key} somebody@else\n"),
        format!("  {kind}\t{key}  a comment\r\n"),
        format!("no-pty {kind} {key}"),
        format!("command=\"echo \\\"a b\\\" c\",no-pty {kind} {key} x"),
        format!("# a note\n\nssh-rsa BBBB other\n{kind} {key}"),
    ] {
        assert!(holds(there.as_bytes(), KEY), "{there:?}");
    }
}

#[test]
fn another_key_a_comment_and_an_unfinished_line_are_not_the_key() {
    let (kind, key) = KEY;
    for other in [
        String::new(),
        format!("# {kind} {key}"),
        format!("{kind} {}", &key[..key.len() - 3]),
        format!("{kind} {key}x"),
        format!("ssh-rsa {key}"),
        format!("ssh-rsa BBBB {kind} {key}"),
        format!("command=\"{kind} {key}\" ssh-rsa BBBB"),
        "\u{0}\u{1}".to_owned(),
    ] {
        assert!(!holds(other.as_bytes(), KEY), "{other:?}");
    }
    assert!(!holds(&[0xff, 0xfe, b'\n', 0xc3], KEY), "not text");
}

#[cfg(unix)]
mod on_a_server {
    use std::{
        fs,
        os::unix::fs::{MetadataExt as _, PermissionsExt as _, symlink},
        path::PathBuf,
    };

    use super::*;
    use crate::{
        SshSession,
        sftp::{SftpLimits, vfs::tests::Fixture},
        testkit::SftpFaults,
    };

    struct Server {
        fixture: Fixture,
        faults: SftpFaults,
    }

    impl Server {
        /// A server whose user has a home of their own, without `.ssh`.
        async fn start() -> Self {
            let mut faults = SftpFaults::default();
            let fixture = Fixture::start(|serve| {
                serve.home = "/home/tester".to_owned();
                faults = serve.faults.clone();
            })
            .await;
            let server = Self { fixture, faults };
            fs::create_dir_all(server.home()).expect("home");
            mode(&server.home(), 0o755);
            server
        }

        fn home(&self) -> PathBuf {
            self.fixture.local("home/tester")
        }

        fn folder(&self) -> PathBuf {
            self.home().join(".ssh")
        }

        fn file(&self) -> PathBuf {
            self.folder().join("authorized_keys")
        }

        /// `.ssh` and `authorized_keys` with `content`, as `ssh-copy-id` leaves them.
        fn with_keys(&self, content: &[u8]) {
            fs::create_dir(self.folder()).expect("folder");
            mode(&self.folder(), 0o700);
            fs::write(self.file(), content).expect("file");
            mode(&self.file(), 0o600);
        }

        fn content(&self) -> String {
            fs::read_to_string(self.file()).expect("the file")
        }

        async fn vfs(&self) -> (SftpVfs, SshSession) {
            self.fixture.vfs_with(SftpLimits::default()).await
        }

        /// What a look and then an attempt say; a stop leaves everything as it was.
        async fn stopped_at(&self) -> KeyStop {
            let (vfs, _session) = self.vfs().await;
            let looked = vfs.look_for_key(LINE).await.expect("a look");
            let written = vfs.append_key(LINE).await.expect("an attempt");
            assert_eq!(self.faults.writes(), 0, "nothing was written");
            match (looked, written) {
                (KeyLook::Stop(looked), KeyWritten::Stop(written)) => {
                    assert_eq!(looked, written);
                    written
                }
                other => panic!("two stops: {other:?}"),
            }
        }
    }

    fn mode(path: &Path, mode: u32) {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("mode");
    }

    fn mode_of(path: &Path) -> u32 {
        fs::metadata(path).expect("there").mode() & 0o7777
    }

    fn stop(place: KeyPlace, trouble: KeyTrouble) -> KeyStop {
        KeyStop { place, trouble }
    }

    #[tokio::test]
    async fn a_missing_folder_and_file_are_made_for_the_owner_alone() {
        let server = Server::start().await;
        let (vfs, _session) = server.vfs().await;
        assert_eq!(
            vfs.look_for_key(LINE).await.expect("a look"),
            KeyLook::Absent
        );
        assert!(!server.folder().exists(), "a look makes nothing");
        assert_eq!(
            vfs.append_key(LINE).await.expect("appended"),
            KeyWritten::Added
        );
        assert_eq!(server.content(), format!("{LINE}\n"));
        assert_eq!(mode_of(&server.folder()), 0o700);
        assert_eq!(mode_of(&server.file()), 0o600);
        assert_eq!(server.faults.writes(), 1, "one write");
        let asked = server.fixture.requests().all();
        assert!(
            !asked.iter().any(|request| request.contains("setstat")),
            "no rights afterwards: {asked:?}"
        );
    }

    #[tokio::test]
    async fn a_file_without_a_final_newline_gets_one_first() {
        let server = Server::start().await;
        server.with_keys(b"ssh-rsa BBBB old@host");
        mode(&server.file(), 0o644);
        let (vfs, _session) = server.vfs().await;
        assert_eq!(
            vfs.append_key(LINE).await.expect("appended"),
            KeyWritten::Added
        );
        assert_eq!(
            server.content(),
            format!("ssh-rsa BBBB old@host\n{LINE}\n"),
            "what was there stays"
        );
        assert_eq!(mode_of(&server.file()), 0o644, "the rights stay");
        assert_eq!(
            server.faults.writes(),
            1,
            "the newline is in the same write"
        );
    }

    #[tokio::test]
    async fn a_key_that_is_there_is_not_written_again() {
        let server = Server::start().await;
        let content = format!("no-pty {} {} mine\nssh-rsa BBBB x\n", KEY.0, KEY.1);
        server.with_keys(content.as_bytes());
        let (vfs, _session) = server.vfs().await;
        assert_eq!(
            vfs.look_for_key(LINE).await.expect("a look"),
            KeyLook::Present
        );
        assert_eq!(
            vfs.append_key(LINE).await.expect("an attempt"),
            KeyWritten::Present
        );
        assert_eq!(server.content(), content);
        assert_eq!(server.faults.writes(), 0);
    }

    #[tokio::test]
    async fn a_linked_folder_and_a_linked_file_are_stops() {
        let server = Server::start().await;
        let elsewhere = server.fixture.local("elsewhere");
        fs::create_dir(&elsewhere).expect("dir");
        mode(&elsewhere, 0o700);
        symlink(&elsewhere, server.folder()).expect("link");
        assert_eq!(
            server.stopped_at().await,
            stop(KeyPlace::Folder, KeyTrouble::Link)
        );
        assert_eq!(fs::read_dir(&elsewhere).expect("dir").count(), 0);

        fs::remove_file(server.folder()).expect("unlinked");
        fs::create_dir(server.folder()).expect("folder");
        mode(&server.folder(), 0o700);
        let target = elsewhere.join("keys");
        fs::write(&target, b"").expect("target");
        mode(&target, 0o600);
        symlink(&target, server.file()).expect("link");
        assert_eq!(
            server.stopped_at().await,
            stop(KeyPlace::File, KeyTrouble::Link)
        );
        assert_eq!(fs::read(&target).expect("target"), b"");
    }

    #[tokio::test]
    async fn rights_for_others_to_write_are_a_stop_and_stay() {
        let server = Server::start().await;
        server.with_keys(b"");
        for (path, place, usual) in [
            (server.home(), KeyPlace::Home, 0o755),
            (server.folder(), KeyPlace::Folder, 0o700),
            (server.file(), KeyPlace::File, 0o600),
        ] {
            for wide in [usual | 0o020, usual | 0o002] {
                mode(&path, wide);
                assert_eq!(
                    server.stopped_at().await,
                    stop(place, KeyTrouble::OpenToOthers)
                );
                assert_eq!(mode_of(&path), wide, "no rights are changed");
            }
            mode(&path, usual);
        }
        assert_eq!(server.content(), "");
    }

    #[tokio::test]
    async fn another_owner_and_the_wrong_kind_are_stops() {
        let server = Server::start().await;
        server.with_keys(b"");
        for (path, place) in [
            ("/home/tester/.ssh", KeyPlace::Folder),
            ("/home/tester/.ssh/authorized_keys", KeyPlace::File),
        ] {
            server.faults.foreign(Some(path));
            assert_eq!(
                server.stopped_at().await,
                stop(place, KeyTrouble::OtherOwner)
            );
        }
        server.faults.foreign(None);

        fs::remove_file(server.file()).expect("removed");
        fs::create_dir(server.file()).expect("dir");
        mode(&server.file(), 0o700);
        assert_eq!(
            server.stopped_at().await,
            stop(KeyPlace::File, KeyTrouble::WrongKind)
        );
        fs::remove_dir_all(server.folder()).expect("removed");
        fs::write(server.folder(), b"").expect("a file");
        mode(&server.folder(), 0o600);
        assert_eq!(
            server.stopped_at().await,
            stop(KeyPlace::Folder, KeyTrouble::WrongKind)
        );
    }

    #[tokio::test]
    async fn a_file_over_the_limit_is_a_stop() {
        let server = Server::start().await;
        server.with_keys(&vec![b'#'; MAX_AUTHORIZED_KEYS + 1]);
        assert_eq!(
            server.stopped_at().await,
            stop(KeyPlace::File, KeyTrouble::TooLarge)
        );
        fs::write(server.file(), vec![b'#'; MAX_AUTHORIZED_KEYS]).expect("file");
        let (vfs, _session) = server.vfs().await;
        assert_eq!(
            vfs.append_key(LINE).await.expect("appended"),
            KeyWritten::Added,
            "exactly the limit is read"
        );
    }

    #[tokio::test]
    async fn a_home_the_server_does_not_have_is_a_stop() {
        let server = Server::start().await;
        fs::remove_dir(server.home()).expect("removed");
        assert_eq!(
            server.stopped_at().await,
            stop(KeyPlace::Home, KeyTrouble::Unknown)
        );
    }

    #[tokio::test]
    async fn a_write_that_broke_off_is_unknown_and_the_next_one_starts_a_new_line() {
        let server = Server::start().await;
        server.with_keys(b"ssh-rsa BBBB x\n");
        let half = LINE.len() / 2;
        server.faults.lose_next_write_after(half);
        let (vfs, _session) = server.vfs().await;
        assert_eq!(
            vfs.append_key(LINE).await.expect("an attempt"),
            KeyWritten::Unknown
        );
        assert!(vfs.is_closed(), "the backend is not used on");

        let (vfs, _session) = server.vfs().await;
        assert_eq!(
            vfs.append_key(LINE).await.expect("appended"),
            KeyWritten::Added
        );
        assert_eq!(
            server.content(),
            format!("ssh-rsa BBBB x\n{}\n{LINE}\n", &LINE[..half])
        );
    }

    #[tokio::test]
    async fn a_write_that_arrived_without_its_answer_is_found_by_the_next_attempt() {
        let server = Server::start().await;
        server.faults.lose_next_write_after(usize::MAX);
        let (vfs, _session) = server.vfs().await;
        assert_eq!(
            vfs.append_key(LINE).await.expect("an attempt"),
            KeyWritten::Unknown
        );
        let (vfs, _session) = server.vfs().await;
        assert_eq!(
            vfs.append_key(LINE).await.expect("an attempt"),
            KeyWritten::Present
        );
        assert_eq!(server.content(), format!("{LINE}\n"), "one line");
    }

    #[tokio::test]
    async fn a_refused_write_is_refused() {
        let server = Server::start().await;
        server.faults.refuse_next_write_after(10);
        let (vfs, _session) = server.vfs().await;
        assert_eq!(
            vfs.append_key(LINE).await.expect("an attempt"),
            KeyWritten::Refused
        );
        assert_eq!(
            vfs.append_key(LINE).await.expect("appended"),
            KeyWritten::Added,
            "the session is still good"
        );
    }
}
