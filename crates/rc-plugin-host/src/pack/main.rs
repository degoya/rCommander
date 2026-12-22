//! `rc-plugin-pack`: the packager of the bundled plugins (RC-120-93). A small binary, so
//! `scripts/build-plugins.sh` does not build the iced program for it; it ships in no package.
//!
//! It takes the lines `rcommander plugin package` and `rcommander plugin conformance` take, as far
//! as the script writes them, over the same library calls (`package_files`,
//! `check_package`). Everything else an author needs is `rcommander plugin`'s.

use std::{path::PathBuf, process::ExitCode};

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand};
use rc_plugin_host::{MAX_PACKAGE_BYTES, PackageFiles, PluginVerifier};

#[derive(Parser)]
#[command(
    name = "rc-plugin-pack",
    version,
    about = "Package and check rCommander's bundled plugins"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Build a .rcplug from a manifest, a component and its translations.
    Package(PackageArgs),
    /// Check a package against everything this rCommander requires of it; exits 1 on a failure.
    Conformance(ConformanceArgs),
}

#[derive(Args)]
struct PackageArgs {
    #[arg(long)]
    manifest: PathBuf,
    /// Shared manifest fields (`plugins/metadata.toml`).
    #[arg(long)]
    defaults: Option<PathBuf>,
    /// The component `wasm-tools component new` made.
    #[arg(long)]
    component: PathBuf,
    /// A folder of `<lang>.json` translations.
    #[arg(long)]
    locales: Option<PathBuf>,
    /// The PEM private key to sign with.
    #[arg(long, required_unless_present = "development")]
    key: Option<PathBuf>,
    #[arg(long)]
    output: PathBuf,
    /// Write an unsigned package, which only development mode accepts.
    #[arg(long, conflicts_with = "key")]
    development: bool,
}

#[derive(Args)]
struct ConformanceArgs {
    /// The `.rcplug` file.
    package: PathBuf,
    /// Accept an unsigned package, as development mode does.
    #[arg(long)]
    development_mode: bool,
}

fn main() -> ExitCode {
    let outcome = match Cli::parse().command {
        Command::Package(args) => package(&args),
        Command::Conformance(args) => conformance(&args),
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("rc-plugin-pack: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn package(args: &PackageArgs) -> Result<()> {
    let key = match &args.key {
        Some(path) => {
            let pem = std::fs::read_to_string(path)
                .with_context(|| format!("read the signing key {}", path.display()))?;
            Some(rc_plugin_host::load_signing_key_pem(&pem)?)
        }
        None => None,
    };
    let files = PackageFiles {
        manifest: &args.manifest,
        defaults: args.defaults.as_deref(),
        component: &args.component,
        locales: args.locales.as_deref(),
        output: &args.output,
    };
    let size = rc_plugin_host::package_files(&files, key.as_ref())?;
    let signing = if key.is_some() { "signed" } else { "unsigned" };
    println!(
        "Packaged {} ({size} bytes, {signing})",
        args.output.display()
    );
    Ok(())
}

fn conformance(args: &ConformanceArgs) -> Result<()> {
    let verifier = PluginVerifier::with_roots(args.development_mode)?;
    let bytes = rc_plugin_host::read_limited(&args.package, MAX_PACKAGE_BYTES)?;
    let runtime = tokio::runtime::Runtime::new().context("start the async runtime")?;
    let report = runtime.block_on(rc_plugin_host::check_package(&bytes, &verifier));
    print!("{}", report.text());
    if !report.passed {
        bail!("the package does not pass conformance");
    }
    Ok(())
}

#[cfg(test)]
#[path = "main_tests.rs"]
mod tests;
