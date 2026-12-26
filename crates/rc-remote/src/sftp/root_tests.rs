//! The server's files as root against the in-process server: each way `sudo` can answer, what is
//! sent to it, and what an overwritten file keeps.

use std::path::Path;

#[cfg(unix)]
use rc_vfs::Settled;
#[cfg(unix)]
use tokio::io::AsyncWriteExt as _;

use super::*;
use crate::{
    sftp::{SftpCase, vfs::tests::Fixture},
    testkit::{Sudo, SudoRule},
};

const SUDO_PASSWORD: &str = "sudo-canary-7f3a";

struct Rooted {
    fixture: Fixture,
    sudo: Sudo,
    #[cfg_attr(
        not(unix),
        expect(dead_code, reason = "only the Unix tests look at it")
    )]
    disk: tempfile::TempDir,
}

/// A login that sees the server's `sftp-server` program, and root's own disk.
async fn rooted(rule: SudoRule) -> Rooted {
    let disk = tempfile::tempdir().expect("root's disk");
    std::fs::create_dir(disk.path().join("root")).expect("root's home");
    std::fs::write(disk.path().join("root/secret"), b"root only").expect("a file");
    let sudo = Sudo::new(rule, disk.path());
    let fixture = Fixture::start(|serve| {
        serve.sudo = Some(sudo.clone());
        serve.copy_data = true;
    })
    .await;
    let program = fixture.local("usr/lib/openssh");
    std::fs::create_dir_all(&program).expect("folder");
    std::fs::write(program.join("sftp-server"), b"").expect("the program");
    Rooted {
        fixture,
        sudo,
        disk,
    }
}

impl Rooted {
    async fn start(&self, password: Option<&str>) -> Result<RootChannel, SftpError> {
        let (login, session) = self.fixture.vfs().await;
        let server = ServerPath::find(&login, None).await?;
        let channel = session.open_channel().await.expect("channel");
        let password = password.map(SecretString::from);
        let limits = SftpLimits::default();
        let started = start_as_root(channel, &server, password.as_ref(), &limits).await;
        // The session stays with the channel.
        std::mem::forget(session);
        started
    }

    async fn refused(&self, password: Option<&str>) -> RootError {
        match self.start(password).await {
            Err(SftpError::Root(error)) => error,
            Err(error) => panic!("another failure: {error}"),
            Ok(_) => panic!("root's files opened"),
        }
    }

    async fn vfs(&self, password: Option<&str>) -> SftpVfs {
        let names = self.start(password).await.expect("names");
        let files = self.start(password).await.expect("files");
        SftpVfs::connect_root(names, files, SftpLimits::default(), SftpCase::Sensitive)
            .await
            .expect("sftp as root")
    }
}

#[tokio::test]
async fn without_a_password_the_files_are_roots() {
    let rooted = rooted(SudoRule::Free).await;
    let vfs = rooted.vfs(None).await;
    assert_eq!(vfs.home(), Path::new("/root"));
    assert!(vfs.stat(Path::new("/root/secret")).await.is_ok());
    let seen = rooted.sudo.seen();
    assert!(seen.passwords.is_empty());
    assert!(
        seen.commands
            .iter()
            .all(|command| command.contains(" sudo -n ")),
        "{:?}",
        seen.commands
    );
}

#[tokio::test]
async fn a_password_goes_to_the_prompt_alone() {
    let rooted = rooted(SudoRule::Password(SUDO_PASSWORD.to_owned())).await;
    assert_eq!(rooted.refused(None).await, RootError::PasswordNeeded);
    assert!(rooted.sudo.seen().passwords.is_empty());
    let vfs = rooted.vfs(Some(SUDO_PASSWORD)).await;
    assert!(vfs.stat(Path::new("/root/secret")).await.is_ok());
    let seen = rooted.sudo.seen();
    assert_eq!(seen.passwords, [SUDO_PASSWORD, SUDO_PASSWORD], "one each");
    assert!(
        !seen.commands.join(" ").contains(SUDO_PASSWORD),
        "never in a command line"
    );
    let prompts: std::collections::HashSet<_> = seen.commands[1..].iter().collect();
    assert_eq!(prompts.len(), 2, "each start has a prompt of its own");
}

#[tokio::test]
async fn a_wrong_password_is_sent_once() {
    let rooted = rooted(SudoRule::Password("another".to_owned())).await;
    let error = rooted.refused(Some(SUDO_PASSWORD)).await;
    assert_eq!(error, RootError::WrongPassword);
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert_eq!(rooted.sudo.seen().passwords, [SUDO_PASSWORD]);
}

#[tokio::test]
async fn a_password_of_two_lines_is_never_sent() {
    let rooted = rooted(SudoRule::Password("another".to_owned())).await;
    let error = rooted.refused(Some("one\ntwo")).await;
    assert_eq!(error, RootError::WrongPassword);
    assert!(rooted.sudo.seen().passwords.is_empty());
}

#[tokio::test]
async fn each_refusal_says_what_it_is() {
    for (rule, expected) in [
        (SudoRule::NeedsTerminal, RootError::NeedsTerminal),
        (SudoRule::NotAllowed, RootError::NotAllowed),
        (SudoRule::Missing, RootError::NoSudo),
        (SudoRule::NoProgram, RootError::NoSftpServer),
    ] {
        let rooted = rooted(rule.clone()).await;
        assert_eq!(rooted.refused(None).await, expected, "{rule:?}");
        let error = rooted.refused(Some(SUDO_PASSWORD)).await;
        assert_eq!(error, expected, "{rule:?} with a password");
        assert!(rooted.sudo.seen().passwords.is_empty());
        assert!(!format!("{error:?} {error}").contains(SUDO_PASSWORD));
    }
}

#[tokio::test]
async fn a_server_without_the_program_starts_nothing() {
    let rooted = rooted(SudoRule::Free).await;
    std::fs::remove_file(rooted.fixture.local("usr/lib/openssh/sftp-server")).expect("removed");
    assert_eq!(rooted.refused(None).await, RootError::NoSftpServer);
    assert!(rooted.sudo.seen().commands.is_empty());
}

#[tokio::test]
async fn the_connections_own_path_is_the_only_one_tried() {
    let rooted = rooted(SudoRule::Free).await;
    let (login, _session) = rooted.fixture.vfs().await;
    std::fs::write(rooted.fixture.local("sftp"), b"").expect("a program");
    let own = ServerPath::find(&login, Some("/sftp")).await.expect("own");
    assert_eq!(own, ServerPath("/sftp".to_owned()));
    for gone in ["/opt/none", "/usr", "/sftp; id"] {
        let error = ServerPath::find(&login, Some(gone)).await;
        assert!(
            matches!(error, Err(SftpError::Root(RootError::NoSftpServer))),
            "{gone}"
        );
    }
}

#[test]
fn a_path_is_plain_letters_for_any_shell() {
    for place in PLACES {
        assert!(ServerPath::parse(place).is_some(), "{place}");
    }
    for bad in [
        "",
        "/",
        "sftp-server",
        "/usr/lib/",
        "/usr/../bin/sh",
        "/a b",
        "/a;id",
        "/a$(id)",
        "/a`id`",
        "/a'b",
        "/a\\b",
        "/a\nb",
        "/\u{fc}",
    ] {
        assert!(ServerPath::parse(bad).is_none(), "{bad:?}");
    }
    assert!(ServerPath::parse(&format!("/{}", "a".repeat(255))).is_none());
}

#[cfg(unix)]
#[tokio::test]
async fn an_overwritten_file_keeps_its_owner_and_rights() {
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};

    let rooted = rooted(SudoRule::Free).await;
    let old = rooted.disk.path().join("root/secret");
    std::fs::set_permissions(&old, std::fs::Permissions::from_mode(0o640)).expect("rights");
    let vfs = rooted.vfs(None).await;
    let write = async |name: &str, settled: Settled<'_>| {
        let mut file = vfs
            .open_settled(Path::new(name), settled)
            .await
            .expect("created");
        file.write_all(b"new").await.expect("written");
        file.shutdown().await.expect("closed");
        let meta = std::fs::metadata(rooted.disk.path().join(&name[1..])).expect("a file");
        meta.mode() & 0o7777
    };
    let replacing = Settled {
        replaces: Some(Path::new("/root/secret")),
        mode: Some(0o777),
        ..Settled::default()
    };
    assert_eq!(write("/root/part", replacing).await, 0o640);
    let owner = std::fs::metadata(&old).expect("the old file");
    let given = format!("fsetstat {}:{}", owner.uid(), owner.gid());
    assert_eq!(rooted.fixture.requests().count(&given), 1);
    let copied = Settled {
        mode: Some(0o4755),
        ..Settled::default()
    };
    assert_eq!(
        write("/root/new", copied).await,
        0o755,
        "no file becomes one that runs as root"
    );
}

/// RC-130-87: a copy the server makes would not be given its owner, rights and time over the open
/// handle, so there is none as root: the caller streams.
#[cfg(unix)]
#[tokio::test]
async fn the_server_copies_nothing_as_root() {
    let rooted = rooted(SudoRule::Free).await;
    let vfs = rooted.vfs(None).await;
    let watch = std::sync::Arc::new(rc_vfs::CopyWatch::new());
    let refused = vfs
        .copy_file(Path::new("/root/secret"), Path::new("/root/copy"), watch)
        .await;
    assert!(
        matches!(refused, Err(rc_vfs::VfsError::Unsupported { .. })),
        "{refused:?}"
    );
    assert!(!rooted.disk.path().join("root/copy").exists());
}
