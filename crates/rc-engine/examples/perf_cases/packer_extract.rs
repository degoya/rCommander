//! The throughput budget of a packer plugin (RC-120-40, `scripts/perf.sh --packer`): one large
//! stored entry read out of an archive of a plugin's format against the same entry of a stored
//! zip through the built-in backend (`docs/plugins.md`, "Throughput without paths or file system
//! access": at least half its speed).
//!
//! `perf packer-extract <work folder> <package> <MiB>` takes the SDK's `ar` packer, built from
//! its scaffold (`scripts/check-sdk-scaffold.sh packer`), installs it in an engine with a new
//! database as a person does, and makes `data.bin` of `<MiB>` MiB of noise, `data.ar` and a
//! stored `data.zip` of it. Then it runs both archives in turn, [`ROUNDS`] rounds after one that
//! does not count: the archive test, which reads the entry to its end and writes nothing, and
//! the unpacking into a new folder beside them. The archives lie in the page cache.
//!
//! It prints `packer_<step>_<way>_mb_s` (MB of 10^6 bytes a second, the median round) for the
//! steps `test` and `extract` and the ways `zip` and `plugin`, `packer_<step>_percent` (the
//! plugin's speed in percent of the zip's), `packer_mib`, and on Linux `rss_peak_packer_kib`. A
//! job that does not complete or records a failure is an error, as is a `data.ar` unpacked to
//! another size.

use std::{
    error::Error,
    fs::File,
    io::Write as _,
    path::Path,
    time::{Duration, Instant},
};

use rc_db::Db;
use rc_engine::{Command, Engine, Outcome, PluginsOutcome};
use rc_ops::{
    ErrorPolicy, ExtractSettings, JobId, JobKind, JobOptions, JobState, PackFormat, PackSettings,
};
use rc_vfs::VfsPath;

use super::{
    archive::{reset_peak, run_job},
    memory_kib,
    system_copy::make_file,
};

/// The rounds that count, of which the median is printed.
const ROUNDS: usize = 3;

/// The two ways, by the archive each reads.
const WAYS: [(&str, &str); 2] = [("zip", "data.zip"), ("plugin", "data.ar")];

pub(super) async fn run(dir: &Path, package: &Path, mib: u64) -> Result<(), Box<dyn Error>> {
    std::fs::create_dir_all(dir)?;
    let engine = Engine::open(VfsPath::local(dir), VfsPath::local(dir)).await?;
    engine.attach_db(Db::open_in_memory().await?);
    let data = tempfile::tempdir_in(dir)?;
    engine.attach_plugins(data.path().to_path_buf(), None);
    install(&engine, package).await?;

    let bytes = mib << 20;
    make_archives(&engine, dir, bytes).await?;

    let mut test = [Vec::new(), Vec::new()];
    let mut extract = [Vec::new(), Vec::new()];
    reset_peak();
    for round in 0..=ROUNDS {
        for (way, (_, name)) in WAYS.iter().enumerate() {
            let archive = dir.join(name);
            let tested = test_archive(&engine, &archive).await?;
            let unpacked = unpack(&engine, &archive, &dir.join("out"), bytes).await?;
            // The first round compiles the plugin and fills the page cache.
            if round > 0 {
                test[way].push(tested);
                extract[way].push(unpacked);
            }
        }
    }
    let peak = memory_kib("VmHWM");
    for (step, times) in [("test", test), ("extract", extract)] {
        let mut speeds = Vec::with_capacity(WAYS.len());
        for ((way, _), mut rounds) in WAYS.iter().zip(times) {
            rounds.sort();
            let median = rounds[rounds.len() / 2].as_secs_f64();
            let speed = bytes as f64 / median.max(f64::MIN_POSITIVE) / 1e6;
            println!("packer_{step}_{way}_mb_s\t{speed:.1}");
            speeds.push(speed);
        }
        println!(
            "packer_{step}_percent\t{:.1}",
            speeds[1] / speeds[0] * 100.0
        );
    }
    println!("packer_mib\t{mib}");
    if let Some(peak) = peak {
        println!("rss_peak_packer_kib\t{peak}");
    }
    Ok(())
}

/// Installs the plugin of `package`, its key confirmed as the preview shows it.
async fn install(engine: &Engine, package: &Path) -> Result<(), Box<dyn Error>> {
    let path = package.display().to_string();
    let preview = engine
        .dispatch(Command::PreviewPlugin { path: path.clone() })
        .await?;
    let Outcome::Plugins(outcome) = preview else {
        return Err("no preview of the package".into());
    };
    let PluginsOutcome::Preview {
        preview, digest, ..
    } = *outcome
    else {
        return Err("no preview of the package".into());
    };
    engine
        .dispatch(Command::InstallPlugin {
            path,
            fingerprint: preview.fingerprint,
            digest,
        })
        .await?;
    Ok(())
}

/// `data.ar` and the stored `data.zip` of the same `bytes` bytes of noise in `dir`.
async fn make_archives(engine: &Engine, dir: &Path, bytes: u64) -> Result<(), Box<dyn Error>> {
    let payload = dir.join("data.bin");
    make_file(&payload, bytes, 0)?;
    let mut ar = File::create(dir.join("data.ar"))?;
    // The header of a member (`sdk/templates/packer/src/lib.rs`, `header`); an even size needs
    // no padding.
    write!(
        ar,
        "!<arch>\n{:<16}{:<12}{:<6}{:<6}{:<8}{bytes:<10}`\n",
        "data.bin/", 0, 0, 0, 100_644
    )?;
    std::io::copy(&mut File::open(&payload)?, &mut ar)?;
    ar.sync_all()?;
    let zip = dir.join("data.zip");
    let pack = JobKind::Pack {
        sources: vec![VfsPath::local(&payload)],
        target: VfsPath::local(&zip),
        settings: PackSettings {
            format: PackFormat::Zip,
            level: 0,
            overwrite: true,
            ..PackSettings::default()
        },
        there: Default::default(),
    };
    run_job(engine, pack).await?;
    File::open(&zip)?.sync_all()?;
    std::fs::remove_file(&payload)?;
    Ok(())
}

/// How long the archive test (Alt+Shift+F9) of `archive` takes.
async fn test_archive(engine: &Engine, archive: &Path) -> Result<Duration, Box<dyn Error>> {
    let started = Instant::now();
    let queued = engine
        .dispatch(Command::ArchiveTest {
            panel: None,
            paths: vec![archive.display().to_string()],
        })
        .await?;
    let Outcome::Jobs { jobs } = queued else {
        return Err("the archive test queued no job".into());
    };
    for job in jobs {
        finished(engine, job.id).await?;
    }
    Ok(started.elapsed())
}

/// How long unpacking `archive` into the new folder `out` takes; the folder goes again.
async fn unpack(
    engine: &Engine,
    archive: &Path,
    out: &Path,
    bytes: u64,
) -> Result<Duration, Box<dyn Error>> {
    if out.exists() {
        std::fs::remove_dir_all(out)?;
    }
    let started = Instant::now();
    let queued = engine
        .dispatch(Command::ArchiveExtract {
            panel: None,
            archives: vec![archive.display().to_string()],
            target: Some(out.display().to_string()),
            settings: ExtractSettings::default(),
            // An error ends the job instead of asking somebody who is not there.
            options: JobOptions {
                on_error: ErrorPolicy::Cancel,
                ..JobOptions::default()
            },
        })
        .await?;
    let Outcome::Job(job) = queued else {
        return Err("the unpacking queued no job".into());
    };
    finished(engine, job.id).await?;
    let took = started.elapsed();
    let written = std::fs::metadata(out.join("data.bin"))?.len();
    if written != bytes {
        return Err(format!("{}: {written} bytes unpacked", archive.display()).into());
    }
    std::fs::remove_dir_all(out)?;
    Ok(took)
}

/// Waits for the job; one that did not complete whole is an error.
async fn finished(engine: &Engine, id: JobId) -> Result<(), Box<dyn Error>> {
    let done = engine.ops().wait(id).await?;
    if done.state != JobState::Completed || !done.failures.is_empty() {
        return Err(format!("the job ended {:?}: {:?}", done.state, done.failures).into());
    }
    Ok(())
}
