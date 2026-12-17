use clap::{Parser, error::ErrorKind};

use super::{Cli, Command, without_serial_number};

fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
    Cli::try_parse_from(std::iter::once("rcommander").chain(args.iter().copied()))
}

#[test]
fn a_path_is_an_argument_and_a_subcommand_name_is_the_subcommand() {
    let cli = parse(&["/data"]).expect("a path");
    assert!(cli.command.is_none());
    assert_eq!(cli.paths, ["/data"]);
    assert!(matches!(
        parse(&["mcp"]).expect("the subcommand").command,
        Some(Command::Mcp)
    ));
    let cli = parse(&["./mcp"]).expect("a path named like a subcommand");
    assert!(cli.command.is_none());
    assert_eq!(cli.paths, ["./mcp"]);
}

fn os(args: &[&str]) -> Vec<std::ffi::OsString> {
    args.iter().map(std::ffi::OsString::from).collect()
}

#[test]
fn the_process_serial_number_is_dropped_only_as_the_launch_argument_on_macos() {
    assert_eq!(
        without_serial_number(os(&["rcommander", "-psn_0_12345"]), true),
        os(&["rcommander"])
    );
    assert_eq!(
        without_serial_number(os(&["rcommander", "-psn_0_1"]), false),
        os(&["rcommander", "-psn_0_1"]),
        "only on macOS"
    );
    for kept in [
        &["rcommander", "--", "-psn_x"][..],
        &["rcommander", "-psn_0_1", "/data"],
        &["rcommander", "backup", "-psn_x"],
    ] {
        assert_eq!(without_serial_number(os(kept), true), os(kept), "{kept:?}");
    }
}

#[test]
fn a_dash_led_name_after_two_dashes_is_a_path_and_other_flags_are_refused_cleanly() {
    let cli = parse(&["--", "-draft"]).expect("a path");
    assert_eq!(cli.paths, ["-draft"]);
    let error = parse(&["-foo"]).err().expect("an unknown flag");
    assert_eq!(error.kind(), ErrorKind::UnknownArgument);
    assert!(parse(&[""]).is_ok());
}

#[test]
fn two_paths_are_both_arguments() {
    let cli = parse(&["/left", "/right"]).expect("two paths");
    assert_eq!(cli.paths, ["/left", "/right"]);
}

#[test]
fn a_flag_after_a_path_is_a_flag_not_a_path() {
    let cli = parse(&["/data", "--screenshots", "s.json", "--out", "o"]).expect("parsed");
    assert_eq!(cli.paths, ["/data"]);
    assert_eq!(
        cli.shots.screenshots.as_deref(),
        Some(std::path::Path::new("s.json"))
    );
}

#[test]
fn after_two_dashes_a_subcommand_name_is_a_path() {
    let cli = parse(&["--", "mcp"]).expect("a path");
    assert!(cli.command.is_none());
    assert_eq!(cli.paths, ["mcp"]);
}

#[test]
fn the_flags_of_the_program_still_work() {
    for flag in ["--version", "--help"] {
        let error = parse(&[flag]).err().expect("printed, not a path");
        assert!(
            matches!(
                error.kind(),
                ErrorKind::DisplayVersion | ErrorKind::DisplayHelp
            ),
            "{flag}: {error}"
        );
    }
}
