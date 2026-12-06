//! A RAR archive through a fake UnRAR (a shell script in a temporary folder, Unix only): it
//! records its arguments, prints a listing for `lt` and an entry's bytes for `p`. What the real
//! program prints is `list_tests.rs`'s; here the backend around it is tested: the tree, the
//! stream, the exit codes, encryption, the read-only refusal and the kill of a cancelled read.

use std::path::PathBuf;

use super::{ArchiveSettings, encrypted_headers};
use crate::{BackendId, archive::ArchiveFormat};

/// RAR 5's signature, then a main archive header (CRC32, size 5, type 1).
const RAR5_HEAD: &[u8] = b"Rar!\x1A\x07\x01\x00\x11\x22\x33\x44\x05\x01\x00\x00\x00\x00";

#[test]
fn encrypted_names_are_told_from_the_first_bytes() {
    assert!(!encrypted_headers(RAR5_HEAD));
    assert!(encrypted_headers(
        b"Rar!\x1A\x07\x01\x00\x11\x22\x33\x44\x0C\x04\x00\x00"
    ));
    // A size of two bytes before the type.
    assert!(encrypted_headers(
        b"Rar!\x1A\x07\x01\x00\x11\x22\x33\x44\x81\x01\x04\x00"
    ));
    assert!(!encrypted_headers(
        b"Rar!\x1A\x07\x00\xCF\x90\x73\x00\x00\x0D\x00"
    ));
    assert!(encrypted_headers(
        b"Rar!\x1A\x07\x00\xCF\x90\x73\x80\x00\x0D\x00"
    ));
    for cut in [
        &b"Rar!\x1A\x07\x01\x00"[..],
        &b"Rar!\x1A\x07\x01\x00\x11\x22\x33\x44\xFF\xFF"[..],
        &b"Rar!\x1A\x07\x00\xCF"[..],
        &b"PK\x03\x04"[..],
        &[][..],
    ] {
        assert!(!encrypted_headers(cut), "{cut:?}");
    }
}

/// UnRAR runs only on a file of this machine.
#[test]
fn the_program_is_kept_only_for_a_local_archive() {
    let settings = ArchiveSettings {
        unrar: Some(PathBuf::from("/usr/bin/unrar")),
        ..ArchiveSettings::default()
    };
    assert_eq!(
        settings.for_outer(&BackendId::Local).unrar,
        settings.unrar,
        "a local file"
    );
    assert_eq!(
        settings
            .for_outer(&BackendId::Sftp { connection_id: 1 })
            .unrar,
        None
    );
    let inner = crate::VfsPath::local("/a.zip");
    let nested = BackendId::Archive {
        outer: Box::new(inner),
        format: ArchiveFormat::Zip,
    };
    assert_eq!(settings.for_outer(&nested).unrar, None);
}

#[cfg(unix)]
mod fake {
    use std::path::{Path, PathBuf};

    use tempfile::TempDir;

    use super::RAR5_HEAD;
    use crate::{
        Vfs,
        archive::{
            ArchiveFormat, ArchiveFs, ArchiveSettings,
            test_support::{local, read},
        },
    };

    const SCRIPT: &str = r#"#!/bin/sh
dir=$(dirname "$0")
printf '%s\n' "$@" > "$dir/args-$1.txt"
case "$1" in
  lt)
    cat "$dir/listing.txt"
    exit "$(cat "$dir/list-exit" 2>/dev/null || echo 0)" ;;
  p)
    for last; do :; done
    case "$last" in
      slow.bin) echo $$ > "$dir/pid"; exec sleep 30 ;;
      locked.txt) exit 11 ;;
    esac
    cat "$dir/entries/$last" ;;
esac
"#;

    const LISTING: &str = "
UNRAR 7.01 freeware      Copyright (c) 1993-2024 Alexander Roshal

Archive: fake.rar
Details: RAR 5

        Name: docs/readme.txt
        Type: File
        Size: 12
 Packed size: 12
  Attributes: -rw-r--r--

        Name: docs
        Type: Directory
  Attributes: drwxr-xr-x

        Name: big.txt
        Type: File
        Size: 3
 Packed size: 3
  Attributes: -rw-r--r--

        Name: secret.txt
        Type: File
        Size: 5
 Packed size: 21
  Attributes: -rw-r--r--
   CRC32 MAC: 01020304
       Flags: encrypted

        Name: slow.bin
        Type: File
        Size: 100
 Packed size: 100
  Attributes: -rw-r--r--

        Name: locked.txt
        Type: File
        Size: 5
 Packed size: 5
  Attributes: -rw-r--r--

        Name: a*b.txt
        Type: File
        Size: 1
 Packed size: 1
  Attributes: -rw-r--r--
";

    struct Fake {
        dir: TempDir,
        archive: PathBuf,
        program: PathBuf,
    }

    impl Fake {
        fn new(head: &[u8]) -> Self {
            use std::os::unix::fs::PermissionsExt as _;
            let dir = tempfile::tempdir().expect("temp");
            let program = dir.path().join("unrar");
            std::fs::write(&program, SCRIPT).expect("script");
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))
                .expect("mode");
            std::fs::write(dir.path().join("listing.txt"), LISTING).expect("listing");
            let entries = dir.path().join("entries").join("docs");
            std::fs::create_dir_all(&entries).expect("entries");
            std::fs::write(entries.join("readme.txt"), b"hello world\n").expect("entry");
            std::fs::write(dir.path().join("entries").join("big.txt"), b"ten bytes!").expect("big");
            let archive = dir.path().join("fake.rar");
            std::fs::write(&archive, head).expect("archive");
            Self {
                dir,
                archive,
                program,
            }
        }

        fn fs(&self, program: Option<&Path>) -> ArchiveFs {
            let settings = ArchiveSettings {
                unrar: program.map(Path::to_path_buf),
                ..ArchiveSettings::default()
            };
            ArchiveFs::new(local(), &self.archive, ArchiveFormat::Rar, settings)
        }

        fn args(&self, command: &str) -> Vec<String> {
            std::fs::read_to_string(self.dir.path().join(format!("args-{command}.txt")))
                .unwrap_or_default()
                .lines()
                .map(str::to_owned)
                .collect()
        }
    }

    async fn code_of_read(fs: &ArchiveFs, path: &str) -> &'static str {
        match fs.open_read(Path::new(path)).await {
            Ok(_) => "opened",
            Err(error) => error.code(),
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_rar_is_listed_and_read_through_the_program() {
        let fake = Fake::new(RAR5_HEAD);
        let fs = fake.fs(Some(fake.program.as_path()));
        let names: Vec<String> = fs
            .list(Path::new("/"))
            .await
            .expect("list")
            .into_iter()
            .map(|entry| entry.name)
            .collect();
        assert_eq!(
            names,
            [
                "a*b.txt",
                "big.txt",
                "docs",
                "locked.txt",
                "secret.txt",
                "slow.bin"
            ]
        );
        let archive = fake.archive.to_string_lossy().into_owned();
        assert_eq!(
            fake.args("lt"),
            [
                "lt",
                "-v",
                "-c-",
                "-cfg-",
                "-p-",
                "-y",
                "-@",
                "-scf",
                "--",
                archive.as_str()
            ]
        );
        assert_eq!(read(&fs, "/docs/readme.txt").await, b"hello world\n");
        assert_eq!(
            fake.args("p"),
            [
                "p",
                "-inul",
                "-c-",
                "-cfg-",
                "-p-",
                "-y",
                "-@",
                "--",
                archive.as_str(),
                "docs/readme.txt"
            ],
            "the stored name after the archive"
        );
        let secret = fs
            .stat_detailed(Path::new("/secret.txt"))
            .await
            .expect("stat");
        assert!(secret.info.encrypted);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn what_cannot_be_read_says_why() {
        let fake = Fake::new(RAR5_HEAD);
        let fs = fake.fs(Some(fake.program.as_path()));
        assert_eq!(code_of_read(&fs, "/secret.txt").await, "rar_encrypted");
        assert_eq!(
            code_of_read(&fs, "/locked.txt").await,
            "rar_encrypted",
            "exit code 11: a password was wanted"
        );
        assert_eq!(
            code_of_read(&fs, "/big.txt").await,
            "archive_limit",
            "more bytes than listed"
        );
        assert_eq!(code_of_read(&fs, "/a*b.txt").await, "unsupported");
        assert_eq!(code_of_read(&fs, "/docs").await, "is_a_directory");
        let write = fs
            .mkdir(Path::new("/new"), false)
            .await
            .expect_err("read-only");
        assert_eq!(write.code(), "rar_read_only");
        let delete = fs
            .remove_file(Path::new("/docs/readme.txt"))
            .await
            .expect_err("read-only");
        assert_eq!(delete.code(), "rar_read_only");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn without_a_program_or_with_encrypted_names_nothing_runs() {
        let fake = Fake::new(RAR5_HEAD);
        let missing = fake.fs(None).list(Path::new("/")).await.expect_err("none");
        assert_eq!(missing.code(), "unrar_missing");
        let gone = fake.dir.path().join("gone");
        let gone = fake
            .fs(Some(gone.as_path()))
            .list(Path::new("/"))
            .await
            .expect_err("gone");
        assert_eq!(gone.code(), "unrar_missing");
        let locked = Fake::new(b"Rar!\x1A\x07\x01\x00\x11\x22\x33\x44\x0C\x04\x00\x00");
        let error = locked
            .fs(Some(locked.program.as_path()))
            .list(Path::new("/"))
            .await
            .expect_err("encrypted");
        assert_eq!(error.code(), "rar_encrypted");
        assert!(locked.args("lt").is_empty(), "UnRAR was not started");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_listing_that_fails_is_a_damaged_archive() {
        let fake = Fake::new(RAR5_HEAD);
        std::fs::write(fake.dir.path().join("list-exit"), "2").expect("exit");
        let error = fake
            .fs(Some(fake.program.as_path()))
            .list(Path::new("/"))
            .await
            .expect_err("fatal");
        assert_eq!(error.code(), "archive_damaged");
        std::fs::write(fake.dir.path().join("list-exit"), "1").expect("exit");
        let fs = fake.fs(Some(fake.program.as_path()));
        assert!(
            fs.list(Path::new("/")).await.is_ok(),
            "a warning keeps the listing"
        );
    }

    /// A read given up before its first byte kills UnRAR, which was still unpacking.
    #[cfg(target_os = "linux")]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_cancelled_read_kills_the_program() {
        use std::time::Duration;

        let fake = Fake::new(RAR5_HEAD);
        let fs = fake.fs(Some(fake.program.as_path()));
        fs.list(Path::new("/")).await.expect("list");
        let opened =
            tokio::time::timeout(Duration::from_secs(1), fs.open_read(Path::new("/slow.bin")))
                .await;
        assert!(opened.is_err(), "nothing arrived");
        let pid_file = fake.dir.path().join("pid");
        let mut pid = String::new();
        for _ in 0..100 {
            pid = std::fs::read_to_string(&pid_file).unwrap_or_default();
            if !pid.trim().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let proc = PathBuf::from("/proc").join(pid.trim());
        assert!(!pid.trim().is_empty(), "the fake started");
        let mut alive = true;
        for _ in 0..150 {
            alive = proc.exists();
            if !alive {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(!alive, "UnRAR still runs as {}", proc.display());
    }
}

/// Against a real UnRAR, by hand: `RC_TEST_UNRAR` names the program and `RC_TEST_RAR_DIR` a
/// folder holding `rar5.rar`, `solid.rar` and `vol.part1.rar`, each packed (`rar a -r`) from
/// `a.txt` ("hello\n"), `sub/b.txt` ("deep\n"), `sub/big.bin` (200 000 bytes) and
/// `\u{dc}n\u{ef} c\u{f8}d\u{e9}/\u{e7}.txt` ("u\n"), with `vol` split into two volumes
/// (`-v100k`).
mod real {
    use std::path::{Path, PathBuf};

    use crate::{
        Vfs,
        archive::{
            ArchiveFormat, ArchiveFs, ArchiveSettings,
            test_support::{local, read},
        },
    };

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "needs a real UnRAR: RC_TEST_UNRAR and RC_TEST_RAR_DIR"]
    async fn a_real_unrar_lists_and_reads_every_kind_of_archive() {
        let program = PathBuf::from(std::env::var("RC_TEST_UNRAR").expect("RC_TEST_UNRAR"));
        let dir = PathBuf::from(std::env::var("RC_TEST_RAR_DIR").expect("RC_TEST_RAR_DIR"));
        for name in ["rar5.rar", "solid.rar", "vol.part1.rar"] {
            let settings = ArchiveSettings {
                unrar: Some(program.clone()),
                ..ArchiveSettings::default()
            };
            let fs = ArchiveFs::new(local(), dir.join(name), ArchiveFormat::Rar, settings);
            let mut names: Vec<String> = fs
                .list(Path::new("/"))
                .await
                .expect("list")
                .into_iter()
                .map(|entry| entry.name)
                .collect();
            names.sort();
            assert_eq!(
                names,
                ["a.txt", "sub", "\u{dc}n\u{ef} c\u{f8}d\u{e9}"],
                "{name}"
            );
            assert_eq!(read(&fs, "/a.txt").await, b"hello\n", "{name}");
            assert_eq!(read(&fs, "/sub/b.txt").await, b"deep\n", "{name}");
            assert_eq!(
                read(&fs, "/\u{dc}n\u{ef} c\u{f8}d\u{e9}/\u{e7}.txt").await,
                b"u\n",
                "{name}"
            );
            assert_eq!(read(&fs, "/sub/big.bin").await.len(), 200_000, "{name}");
        }
    }
}
