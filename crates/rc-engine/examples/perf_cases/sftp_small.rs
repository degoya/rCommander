//! The SFTP case of the measurements (RC-120-27, `scripts/perf.sh --sftp`): a folder of many
//! small files copied to the OpenSSH server of `scripts/live-servers/sftp` and back, then deleted
//! there - each a job of the queue, as F5 and F8 run them, so every request a file costs is in
//! the time. The server is a container on this machine: what is measured is the requests, not
//! a network.
//!
//! `perf sftp-small <work folder> <files> <host> <port> <user>`, the password in
//! `RC_PERF_SFTP_PASSWORD` (the container's dummy), prints `sftp_up`, `sftp_down` and
//! `sftp_delete` in milliseconds, `sftp_files`, and the resident memory peak. A job that does
//! not complete, or a copy back that is not every file, is an error.

use std::{
    error::Error,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use rc_db::{Db, SECRET_COLUMNS};
use rc_engine::{
    Command, DeleteMode, DeleteRequest, Engine, EngineError, ErrorPolicy, HostKeyAnswer, JobId,
    JobOptions, JobState, Outcome, PanelId, QuickConnectRequest, SecretParam, TransferRequest,
};
use rc_vault::{KdfParams, ManualClock, Vault, VaultOptions};
use rc_vfs::VfsPath;

use super::memory_kib;

/// The vault's master password in the measurement's own database (a dummy).
const MASTER: &str = "perf measurement master password";
/// The server's folder the files go into, below the user's home.
const REMOTE: &str = "/home/tester";
/// How long one job may take.
const LIMIT: Duration = Duration::from_secs(3600);

/// Where the case connects.
pub(super) struct Server {
    pub host: String,
    pub port: u16,
    pub user: String,
}

pub(super) async fn run(dir: &Path, files: usize, server: &Server) -> Result<(), Box<dyn Error>> {
    let password = std::env::var("RC_PERF_SFTP_PASSWORD")
        .map_err(|_| "RC_PERF_SFTP_PASSWORD is not set (scripts/perf.sh --sftp sets it)")?;
    std::fs::create_dir(dir)?;
    let source = dir.join("small");
    make(&source, files)?;
    let engine = engine(dir).await?;
    quick_connect(&engine, server, &password).await?;
    let named = format!("sftp://{}@{}:{}", server.user, server.host, server.port);
    let options = JobOptions {
        on_error: ErrorPolicy::Cancel,
        ..JobOptions::default()
    };

    let started = Instant::now();
    let up = transfer(
        &engine,
        PanelId::Left,
        source.display().to_string(),
        format!("{named}{REMOTE}"),
        options,
    )
    .await?;
    finished(&engine, up).await?;
    println!("sftp_up\t{:.1}", milliseconds(started));

    let back = dir.join("back");
    std::fs::create_dir(&back)?;
    let started = Instant::now();
    let down = transfer(
        &engine,
        PanelId::Right,
        format!("{named}{REMOTE}/small"),
        back.display().to_string(),
        options,
    )
    .await?;
    finished(&engine, down).await?;
    println!("sftp_down\t{:.1}", milliseconds(started));
    let came_back = std::fs::read_dir(back.join("small"))?.count();
    if came_back != files {
        return Err(format!("{came_back} of {files} files came back").into());
    }

    // F8 on the server's panel: a path on the panel's backend, as the window sends it.
    let started = Instant::now();
    let delete = job(engine
        .dispatch(Command::OpsDelete(DeleteRequest {
            panel: Some(PanelId::Right),
            sources: vec![format!("{REMOTE}/small")],
            mode: DeleteMode::Permanent,
            on_error: ErrorPolicy::Cancel,
            queue: None,
            delete_last_copies: false,
        }))
        .await)?;
    finished(&engine, delete).await?;
    println!("sftp_delete\t{:.1}", milliseconds(started));
    println!("sftp_files\t{files}");
    if let Some(peak) = memory_kib("VmHWM") {
        println!("rss_peak_kib\t{peak}");
    }
    Ok(())
}

fn milliseconds(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}

/// `files` files of 1 to 1024 bytes in `dir`, which must not exist.
fn make(dir: &Path, files: usize) -> std::io::Result<()> {
    std::fs::create_dir(dir)?;
    for index in 0..files {
        let bytes = 1 + index % 1024;
        std::fs::write(dir.join(format!("f{index:07}.dat")), vec![b'x'; bytes])?;
    }
    Ok(())
}

/// An engine on `dir` with a database and an unlocked vault of its own, as the live tests have
/// one (`tests/live/mod.rs`).
async fn engine(dir: &Path) -> Result<Engine, Box<dyn Error>> {
    let db = Db::open(dir.join("rcommander.db")).await?;
    let engine = Engine::open(VfsPath::local(dir), VfsPath::local(dir)).await?;
    engine.attach_db(db.clone());
    engine.attach_agent_sources(Vec::new());
    let vault = Vault::open_with(
        db,
        VaultOptions {
            clock: Arc::new(ManualClock::new()),
            kdf: KdfParams::MIN,
            failure_delay: Duration::ZERO,
            secret_columns: SECRET_COLUMNS,
        },
    )
    .await?;
    engine.attach_vault(vault);
    engine
        .dispatch(Command::CreateVault {
            password: SecretParam::from(MASTER),
        })
        .await?;
    Ok(engine)
}

/// Ctrl+N in the right panel: the server's unknown key trusted once, then the connection.
async fn quick_connect(
    engine: &Engine,
    server: &Server,
    password: &str,
) -> Result<(), Box<dyn Error>> {
    let request = QuickConnectRequest {
        panel: Some(PanelId::Right),
        host: server.host.clone(),
        port: Some(server.port),
        user: server.user.clone(),
        password: Some(SecretParam::from(password)),
        ..QuickConnectRequest::default()
    };
    match engine
        .dispatch(Command::QuickConnect(request.clone()))
        .await
    {
        Ok(_) => return Ok(()),
        Err(error) if error.code() == "host_key_unknown" => {}
        Err(error) => return Err(error.into()),
    }
    let question = engine
        .host_key_questions()
        .pop()
        .ok_or("the connection failed without a host key question")?;
    engine
        .dispatch(Command::AnswerHostKey {
            question: question.id,
            answer: HostKeyAnswer::ConnectOnce,
        })
        .await?;
    match engine.dispatch(Command::QuickConnect(request)).await? {
        Outcome::Panel(_) => Ok(()),
        other => Err(format!("the connection answered {other:?}").into()),
    }
}

/// Queues a copy of `source` into `target`, sent from `panel`: a target is read against the
/// other panel's backend, as the F5 dialog's is.
async fn transfer(
    engine: &Engine,
    panel: PanelId,
    source: String,
    target: String,
    options: JobOptions,
) -> Result<JobId, Box<dyn Error>> {
    let request = TransferRequest {
        panel: Some(panel),
        sources: vec![source],
        target: Some(target),
        options,
        rename_mask: None,
    };
    job(engine.dispatch(Command::OpsCopy(request)).await)
}

fn job(outcome: Result<Outcome, EngineError>) -> Result<JobId, Box<dyn Error>> {
    match outcome? {
        Outcome::Job(job) => Ok(job.id),
        other => Err(format!("a job was expected, not {other:?}").into()),
    }
}

/// Waits until the job is over; an error unless it completed without a failure.
async fn finished(engine: &Engine, job: JobId) -> Result<(), Box<dyn Error>> {
    let started = Instant::now();
    loop {
        let snapshot = engine.ops().job(job)?;
        if snapshot.state.is_finished() {
            if snapshot.state != JobState::Completed || !snapshot.failures.is_empty() {
                return Err(format!("{:?}: {:?}", snapshot.state, snapshot.failures).into());
            }
            return Ok(());
        }
        if started.elapsed() > LIMIT {
            return Err(format!("the job ran past {LIMIT:?}").into());
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
