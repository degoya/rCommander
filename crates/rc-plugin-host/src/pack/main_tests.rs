use clap::Parser as _;

use super::{Cli, Command};

/// The lines `scripts/build-plugins.sh` writes; a package is signed unless it is asked not to be.
#[test]
fn it_takes_the_lines_of_build_plugins_sh() {
    let package = [
        "rc-plugin-pack",
        "package",
        "--manifest",
        "m.toml",
        "--component",
        "c.wasm",
        "--output",
        "p.rcplug",
        "--defaults",
        "plugins/metadata.toml",
        "--locales",
        "locales",
    ];
    let with = |more: &[&'static str]| Cli::try_parse_from([&package[..], more].concat());
    assert!(with(&["--key", "k.pem"]).is_ok());
    assert!(with(&["--development"]).is_ok());
    assert!(with(&[]).is_err(), "neither a key nor --development");
    assert!(with(&["--key", "k.pem", "--development"]).is_err());

    let checked = Cli::try_parse_from([
        "rc-plugin-pack",
        "conformance",
        "p.rcplug",
        "--development-mode",
    ])
    .expect("conformance");
    assert!(matches!(checked.command, Command::Conformance(args) if args.development_mode));
}
