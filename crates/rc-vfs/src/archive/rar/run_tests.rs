//! UnRAR's command lines and exit codes.

use std::{ffi::OsString, path::Path};

use super::{arguments, list, print};

fn words(items: &[&str]) -> Vec<OsString> {
    items.iter().map(OsString::from).collect()
}

/// The switches are fixed, the archive and the entry come after `--`, one argument each - also a
/// name that looks like a switch, a file list or has spaces.
#[test]
fn the_archive_and_the_entry_follow_the_fixed_switches() {
    let program = Path::new("/usr/bin/unrar");
    let archive = Path::new("/data/-x @list.rar");
    assert_eq!(
        arguments(&list(program, archive)),
        words(&[
            "lt",
            "-v",
            "-c-",
            "-cfg-",
            "-p-",
            "-y",
            "-@",
            "-scf",
            "--",
            "/data/-x @list.rar"
        ])
    );
    assert_eq!(
        arguments(&print(program, archive, "@names -r.txt")),
        words(&[
            "p",
            "-inul",
            "-c-",
            "-cfg-",
            "-p-",
            "-y",
            "-@",
            "--",
            "/data/-x @list.rar",
            "@names -r.txt"
        ])
    );
}

/// No password is ever on a command line: `-p-` asks for none and passes none.
#[test]
fn no_password_reaches_the_command_line() {
    let command = print(Path::new("unrar"), Path::new("a.rar"), "b");
    let passwords: Vec<OsString> = arguments(&command)
        .into_iter()
        .filter(|word| word.to_string_lossy().starts_with("-p"))
        .collect();
    assert_eq!(passwords, words(&["-p-"]));
    assert!(
        command
            .get_envs()
            .any(|(name, value)| name == "RAR" && value.is_none()),
        "the RAR variable, which could carry switches, is taken away"
    );
}

#[cfg(unix)]
#[test]
fn exit_codes_say_what_went_wrong() {
    use std::os::unix::process::ExitStatusExt as _;
    use std::process::ExitStatus;

    use super::status_error;

    let code =
        |code: i32| status_error(ExitStatus::from_raw(code << 8), Path::new("/a.rar")).code();
    assert_eq!(code(11), "rar_encrypted");
    assert_eq!(code(10), "not_found");
    assert_eq!(code(3), "archive_damaged");
    assert_eq!(code(2), "archive_damaged");
    let killed = status_error(ExitStatus::from_raw(9), Path::new("/a.rar"));
    assert_eq!(killed.code(), "archive_damaged");
}
