//! `rcommander --screenshots <scenes.json> --out <dir> [--demo-root <dir>]` (RC-100-45): the
//! pictures of the website and the wiki, taken of the real window on Windows.
//!
//! The run never touches the person's data: its database lies in a throwaway profile under the
//! temporary folder, its panels show a demo tree (`demo.rs`) in a folder of its own, and its
//! connections are made-up ones without a secret. No MCP server starts, nothing connects,
//! nothing of the last run is restored, and no thumbnail goes to the person's cache folder.
//! Besides the shell of the scene `terminal` it starts only `git`, for the demo tree's repository:
//! to make it, shut off from the person's configuration (`repo.rs`), and for the marks of the
//! scene `git-status`. Each scene of the file (`scenes.rs`) switches the look, runs its steps -
//! keys, commands, a dialog opened - waits for the window to draw, and saves
//! `iced::window::screenshot` as `<dir>/<scene>.png` (`out.rs`); then the window closes, the
//! demo tree and the profile go, and `<dir>/screenshots.json` says what was taken or why not -
//! and which scenes were skipped on this machine (a scene naming `{wsl}` without WSL, RC-100-56).
//! There is no MCP tool for it: a picture of the real window could show a secret.
//!
//! The module is a child of `app::startup` (declared there) so that it starts the window through
//! the same `App::boot` with a setup of its own.

mod demo;
mod opening;
mod out;
mod photos;
mod places;
mod repo;
mod scenes;
mod shooter;

use std::{
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, anyhow, bail};
use rc_db::Db;
use rc_engine::{
    Command, Engine, Outcome, VfsPath,
    settings::{DIALOG_WINDOWS_KEY, GIT_STATUS_KEY, THUMBNAIL_DISK_CACHE_KEY},
};
use rc_vault::Vault;
use serde_json::Value;

use self::{
    out::{Manifest, OutDir},
    scenes::Plan,
    shooter::Report,
};
use super::Setup;
use crate::recover::LockOrRecover as _;
use crate::{
    app::{
        drive_bar::DriveBarLayout,
        window_state::{Geometry, WindowState},
    },
    mcp::McpStatus,
    theme,
};

/// How long the engine's tasks get to end after the window closed.
const SHUTDOWN: Duration = Duration::from_secs(3);

/// The hidden flags; `rcommander --help` does not list them.
#[derive(Debug, Default, clap::Args)]
pub struct Flags {
    /// The scene file: take its screenshots and exit.
    #[arg(long, hide = true, value_name = "SCENES", requires = "out")]
    pub screenshots: Option<PathBuf>,
    /// The folder the pictures and screenshots.json go to.
    #[arg(long, hide = true, value_name = "DIR", requires = "screenshots")]
    pub out: Option<PathBuf>,
    /// The folder the demo files are made in, whose path the pictures show; missing or empty,
    /// and removed at the end. A folder of the throwaway profile when left out.
    #[arg(long, hide = true, value_name = "DIR", requires = "screenshots")]
    pub demo_root: Option<PathBuf>,
}

/// Takes the screenshots when `flags` ask for them; `None` when they do not.
pub fn run_if_asked(flags: &Flags) -> Option<ExitCode> {
    let scenes = flags.screenshots.as_deref()?;
    let out = flags.out.as_deref()?;
    Some(match run(scenes, out, flags.demo_root.as_deref()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // Shown when started from a shell; the manifest says it in any case.
            eprintln!("rcommander --screenshots: {error:#}");
            ExitCode::FAILURE
        }
    })
}

fn run(scenes: &Path, out: &Path, demo_root: Option<&Path>) -> Result<()> {
    let out = OutDir::prepare(out)?;
    let manifest = out.manifest()?;
    if manifest.exists() {
        fs::remove_file(&manifest)
            .with_context(|| format!("{} cannot be removed", manifest.display()))?;
    }
    let report = Arc::new(Mutex::new(Report::default()));
    let shot = shoot(scenes, &out, demo_root, &report);
    let mut report = std::mem::take(&mut *report.lock_or_recover("screenshots.report"));
    if let Err(error) = shot {
        report.error.get_or_insert_with(|| format!("{error:#}"));
    }
    let ok = report.error.is_none();
    let written = out::write_manifest(
        &manifest,
        &Manifest {
            version: env!("CARGO_PKG_VERSION"),
            ok,
            error: report.error.clone(),
            shots: report.shots,
            skipped: report.skipped,
        },
    );
    match report.error {
        Some(error) => bail!(error),
        None => written,
    }
}

/// The scene file's text, of at most [`scenes::MAX_FILE_BYTES`].
fn read_scenes(path: &Path) -> Result<String> {
    let meta = fs::metadata(path).with_context(|| format!("{} cannot be read", path.display()))?;
    if !meta.is_file() || meta.len() > scenes::MAX_FILE_BYTES {
        bail!(
            "{} is no file of at most {} bytes",
            path.display(),
            scenes::MAX_FILE_BYTES
        );
    }
    fs::read_to_string(path).with_context(|| format!("{} cannot be read", path.display()))
}

/// The distribution `{wsl}` stands for, as the drive bar lists them (`wsl.list_distros`);
/// `None` where there is none or the list cannot be read.
async fn wsl_distro(engine: &Engine) -> Option<String> {
    match engine.dispatch(Command::ListWslDistros).await {
        Ok(Outcome::WslDistros { distros }) => places::pick(&distros).map(str::to_owned),
        Ok(_) => None,
        Err(error) => {
            eprintln!(
                "rcommander --screenshots: the WSL distributions cannot be read: {}",
                error.code()
            );
            None
        }
    }
}

/// The run between the output folder and the manifest: the profile and the demo folder made,
/// the scenes read, the window shown, both folders removed again whatever happened.
fn shoot(
    scenes: &Path,
    out: &OutDir,
    demo_root: Option<&Path>,
    report: &Arc<Mutex<Report>>,
) -> Result<()> {
    let profile = Scratch::new(make_profile()?);
    let demo = match demo_root {
        Some(root) => Scratch::new(demo::claim(root)?),
        None => {
            let root = profile.0.join("demo");
            fs::create_dir(&root).with_context(|| format!("{} cannot be made", root.display()))?;
            Scratch(root, false)
        }
    };
    let text = read_scenes(scenes)?;
    demo::write_tree(&demo.0)?;
    // A repository that cannot be made costs one scene its marks, not the run.
    if let Err(error) =
        repo::Isolation::new(&profile.0).and_then(|isolation| repo::make(&demo.0, &isolation))
    {
        eprintln!(
            "rcommander --screenshots: the demo repository is not made, the scene git-status \
             shows no marks: {error:#}"
        );
    }
    let runtime = tokio::runtime::Runtime::new().context("no runtime starts")?;
    let shown = runtime
        .block_on(prepare(scenes, &text, &profile.0, &demo.0))
        .and_then(|(setup, plan)| {
            for skipped in &plan.skipped {
                eprintln!(
                    "rcommander --screenshots: scene '{}' skipped: {}",
                    skipped.name, skipped.reason
                );
            }
            report
                .lock_or_recover("screenshots.report")
                .skipped
                .clone_from(&plan.skipped);
            shooter::show(setup, plan, out.clone(), Arc::clone(report))
                .map_err(|error| anyhow!("the window does not run: {error}"))
        });
    // The engine's tasks end before the files they may hold open are removed.
    runtime.shutdown_timeout(SHUTDOWN);
    rc_engine::unpacked::remove_own();
    drop(demo);
    drop(profile);
    shown
}

/// The database, the engine on the demo tree and the window's start, as `startup::prepare`
/// makes them for a real run; then the scenes of `text` (read from `file`), checked once the
/// engine has said which WSL distribution `{wsl}` stands for.
async fn prepare(file: &Path, text: &str, profile: &Path, demo: &Path) -> Result<(Setup, Plan)> {
    let db = Db::open(profile.join("rcommander.db"))
        .await
        .map_err(|error| anyhow!("the throwaway database does not open: {error}"))?;
    theme::init(true);
    // The website's and the wiki's pictures are English, whatever the machine's language.
    crate::locale::choose_setting("en");
    let engine = Engine::open(VfsPath::local(demo), VfsPath::local(demo.join("Projects")))
        .await
        .map_err(|error| anyhow!("the demo folders do not open: {}", error.code()))?;
    if let Ok(Outcome::Terminals { shells, .. }) = engine.dispatch(Command::ListTerminals {}).await
    {
        crate::term::set_shells(shells);
    }
    engine.attach_db(db.clone());
    // The large dialogs over the main window, so its picture shows them in place; and the demo's
    // thumbnails only in memory, never in the person's cache folder (RC-100-89).
    for key in [DIALOG_WINDOWS_KEY, THUMBNAIL_DISK_CACHE_KEY] {
        engine
            .dispatch(Command::SetSetting {
                key: key.to_owned(),
                value: Value::Bool(false),
            })
            .await
            .map_err(|error| anyhow!("{key} is not set: {}", error.code()))?;
    }
    // The marks of the scene git-status (RC-100-97): git may run for this machine's folders, a
    // protected choice the window makes; outside the demo's repository no git starts.
    engine
        .set_protected_setting(GIT_STATUS_KEY, &Value::String("local".to_owned()))
        .await
        .map_err(|error| anyhow!("{GIT_STATUS_KEY} is not set: {}", error.code()))?;
    let vault = Vault::open(db.clone())
        .await
        .map_err(|error| anyhow!("the vault does not open: {}", error.code()))?;
    engine.attach_vault(vault);
    demo::add_connections(&engine).await?;
    demo::add_theme(&engine).await?;
    let keymap = engine.keymap().await;
    let wsl = wsl_distro(&engine).await;
    let plan = scenes::parse(text, &demo.display().to_string(), wsl.as_deref())
        .with_context(|| format!("in {}", file.display()))?;
    let geometry = Geometry {
        width: plan.width as f32,
        height: plan.height as f32,
        position: None,
        maximized: false,
    };
    let setup = Setup {
        keymap,
        engine,
        db: Some(db),
        geometry: WindowState::new(Some(geometry)).geometry(),
        drive_layout: DriveBarLayout::default(),
        mcp: McpStatus::Off,
        server: Arc::new(Mutex::new(None)),
        theme: theme::ThemeChoice::Dark,
        notice: None,
        masks: Vec::new(),
        info: None,
        dialogs: Vec::new(),
        workspace: None,
    };
    Ok((setup, plan))
}

/// A fresh folder for the throwaway profile under the temporary folder.
fn make_profile() -> Result<PathBuf> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let path = std::env::temp_dir().join(format!(
        "rcommander-screenshots-{}-{nanos}",
        std::process::id()
    ));
    // `create_dir`, not `create_dir_all`: a folder already there is someone else's.
    fs::create_dir(&path).with_context(|| format!("{} cannot be made", path.display()))?;
    Ok(path)
}

/// A folder this run made, removed with everything in it when dropped - unless it lies inside
/// another one that is (`false`).
struct Scratch(PathBuf, bool);

impl Scratch {
    fn new(path: PathBuf) -> Self {
        Self(path, true)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if self.1 && fs::remove_dir_all(&self.0).is_err() {
            eprintln!(
                "rcommander --screenshots: {} was left behind",
                self.0.display()
            );
        }
    }
}
