//! How long the panels' state is held while a large folder is refreshed or filtered (the audit's
//! L3, RC-120-88): every command and every redraw reads that state, so a long hold is a stalled
//! window.
//!
//! `perf panel-lock <folder>` lists `<folder>` in the left panel and prints for each step, in
//! milliseconds, `lock_<step>` - the longest a second thread waited for the other panel's
//! snapshot while the step ran, the worst of [`ROUNDS`] - and `took_<step>`, the step itself.
//! `lock_idle` is the same wait with nothing running, the noise of the machine.

use std::{
    error::Error,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use rc_engine::{Command, Engine, MaskRequest, PanelId};
use rc_vfs::VfsPath;

use super::LEFT;

/// How often each step runs.
const ROUNDS: usize = 5;

pub(super) async fn run(folder: &Path) -> Result<(), Box<dyn Error>> {
    let start = folder.parent().unwrap_or(Path::new("/"));
    let engine = Engine::open(VfsPath::local(start), VfsPath::local(start)).await?;
    let path = folder.display().to_string();
    engine
        .dispatch(Command::Navigate { panel: LEFT, path })
        .await?;
    while engine.panel(PanelId::Left).listing.is_some() {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    println!(
        "lock_entries\t{}",
        engine.panel(PanelId::Left).entries.len()
    );
    let filter = |pattern: Option<&str>| Command::Filter {
        panel: LEFT,
        pattern: pattern.map(str::to_owned),
        last: false,
    };
    watched(&engine, "idle", None).await?;
    watched(&engine, "refresh", Some(Command::Refresh { panel: LEFT })).await?;
    let all = Command::SelectByMask(MaskRequest {
        panel: LEFT,
        mask: Some("*.*".to_owned()),
    });
    watched(&engine, "select", Some(all)).await?;
    let refresh = Command::Refresh { panel: LEFT };
    watched(&engine, "refresh_selected", Some(refresh)).await?;
    watched(&engine, "filter", Some(filter(Some("*5.dat")))).await?;
    let refresh = Command::Refresh { panel: LEFT };
    watched(&engine, "refresh_filtered", Some(refresh)).await?;
    watched(&engine, "filter_off", Some(filter(None))).await?;
    Ok(())
}

/// Runs `step` [`ROUNDS`] times beside a thread that asks for the right panel without a pause.
async fn watched(engine: &Engine, name: &str, step: Option<Command>) -> Result<(), Box<dyn Error>> {
    let (mut held, mut took) = (Duration::ZERO, Duration::ZERO);
    for _ in 0..ROUNDS {
        let done = Arc::new(AtomicBool::new(false));
        let watcher = std::thread::spawn({
            let (engine, done) = (engine.clone(), Arc::clone(&done));
            move || {
                let mut longest = Duration::ZERO;
                while !done.load(Ordering::Relaxed) {
                    let asked = Instant::now();
                    std::hint::black_box(engine.panel(PanelId::Right));
                    longest = longest.max(asked.elapsed());
                    std::thread::sleep(Duration::from_micros(50));
                }
                longest
            }
        });
        let started = Instant::now();
        match &step {
            Some(step) => {
                engine.dispatch(step.clone()).await?;
            }
            None => tokio::time::sleep(Duration::from_millis(100)).await,
        }
        took = took.max(started.elapsed());
        done.store(true, Ordering::Relaxed);
        held = held.max(watcher.join().map_err(|_| "the watcher ended")?);
    }
    println!("lock_{name}\t{:.1}", held.as_secs_f64() * 1000.0);
    println!("took_{name}\t{:.1}", took.as_secs_f64() * 1000.0);
    Ok(())
}
