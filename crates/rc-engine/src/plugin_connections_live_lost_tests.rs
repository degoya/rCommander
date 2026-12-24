//! Uploads to a real bucket, through the bundled S3 plugin, over a connection that breaks
//! (RC-130-72): a file is sent again until it is whole, and one that arrived without its answer is
//! neither sent again nor asked about.

use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use rc_ops::{ConflictChoice, RetryPolicy};
use rc_vfs::{BackendId, VfsPath};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::{
        TcpListener, TcpStream,
        tcp::{OwnedReadHalf, OwnedWriteHalf},
    },
};

use super::{S3, connected_at, run, transfer, var};
use crate::{Command, PanelId};

/// What happens to the requests that start with `method` and name `target`, `left` more times.
#[derive(Clone, Debug)]
struct Fault {
    method: &'static str,
    target: &'static str,
    /// The connection breaks once so many bytes of the request went through; `None`: once the server
    /// answers, before a byte of that comes back.
    after: Option<usize>,
    left: u32,
}

type Plan = Arc<Mutex<Option<Fault>>>;

/// Takes one of the times the fault is to happen.
fn happens(plan: &Plan) -> bool {
    let mut plan = plan.lock().expect("the plan");
    match plan.as_mut() {
        Some(fault) if fault.left > 0 => {
            fault.left -= 1;
            true
        }
        _ => false,
    }
}

/// The fault that waits for the request which begins with `bytes`.
fn meant(plan: &Plan, bytes: &[u8]) -> Option<Fault> {
    let line = bytes.split(|byte| *byte == b'\r').next()?;
    let line = String::from_utf8_lossy(line).into_owned();
    let plan = plan.lock().expect("the plan");
    let fault = plan.clone().filter(|fault| fault.left > 0)?;
    (line.starts_with(fault.method) && line.contains(fault.target)).then_some(fault)
}

fn begins_a_request(bytes: &[u8]) -> bool {
    [&b"GET "[..], b"HEAD ", b"PUT ", b"POST ", b"DELETE "]
        .iter()
        .any(|method| bytes.starts_with(method))
}

/// What the plugin sends, until the connection breaks or ends. A request begins with a read of its
/// own: the one before it has its answer by then.
async fn up(mut near: OwnedReadHalf, mut far: OwnedWriteHalf, plan: Plan, mute: &AtomicBool) {
    let mut part = vec![0_u8; 16 * 1024];
    let mut limit = None;
    let mut sent = 0;
    while let Ok(read) = near.read(&mut part).await {
        if read == 0 {
            return;
        }
        let bytes = &part[..read];
        if begins_a_request(bytes) {
            let fault = meant(&plan, bytes);
            mute.store(
                fault.as_ref().is_some_and(|fault| fault.after.is_none()),
                Ordering::SeqCst,
            );
            limit = fault.and_then(|fault| fault.after);
            sent = 0;
        }
        sent += read;
        if limit.is_some_and(|limit| sent > limit) && happens(&plan) {
            return;
        }
        if far.write_all(bytes).await.is_err() {
            return;
        }
    }
}

/// What the server answers, until it is muted.
async fn down(mut far: OwnedReadHalf, mut near: OwnedWriteHalf, plan: Plan, mute: &AtomicBool) {
    let mut part = vec![0_u8; 16 * 1024];
    while let Ok(read) = far.read(&mut part).await {
        if read == 0 || (mute.load(Ordering::SeqCst) && happens(&plan)) {
            return;
        }
        if near.write_all(&part[..read]).await.is_err() {
            return;
        }
    }
}

/// A way to the server at `address` that breaks as the plan says: its address and the plan.
async fn breaking(address: &str) -> (String, Plan) {
    let server = address.strip_prefix("http://").expect("plain HTTP");
    let server = server.trim_end_matches('/').to_owned();
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let port = listener.local_addr().expect("bound").port();
    let plan = Plan::default();
    let shared = Arc::clone(&plan);
    tokio::spawn(async move {
        while let Ok((near, _)) = listener.accept().await {
            let Ok(far) = TcpStream::connect(&server).await else {
                continue;
            };
            let plan = Arc::clone(&shared);
            tokio::spawn(async move {
                let (from_near, to_near) = near.into_split();
                let (from_far, to_far) = far.into_split();
                let mute = AtomicBool::new(false);
                // The first that ends takes both connections with it.
                tokio::select! {
                    () = up(from_near, to_far, Arc::clone(&plan), &mute) => {}
                    () = down(from_far, to_near, plan, &mute) => {}
                }
            });
        }
    });
    (format!("http://127.0.0.1:{port}"), plan)
}

/// The plugin itself sends a request that may run twice up to three times, so those faults come up
/// to three times before the job hears of them.
#[tokio::test]
#[ignore = "needs the server of scripts/live-servers/s3/run.sh"]
async fn an_upload_waits_for_its_connection() {
    let Some(address) = var("URL") else {
        eprintln!("skipped: no server (scripts/live-servers/s3/run.sh starts one)");
        return;
    };
    let (address, plan) = breaking(&address).await;
    let (root, engine, id) = connected_at(&address).await;
    // The other panel opens the drive: a source without a scheme is on the active panel's.
    let open = Command::Navigate {
        panel: Some(PanelId::Right),
        path: format!("s3://{id}/"),
    };
    engine.dispatch(open).await.expect("shown");
    engine.ops().set_retry(RetryPolicy {
        attempts: 3,
        delay: Duration::from_millis(100),
    });
    let at = |path: &str| VfsPath {
        backend: BackendId::Plugin {
            plugin: S3.to_owned(),
            connection_id: Some(id.0),
        },
        path: path.into(),
    };
    let vfs = engine.vfs(&at("/")).expect("the bucket");
    let bytes =
        |size: u32| -> Vec<u8> { (0..size).map(|at| (at / 997).to_le_bytes()[0]).collect() };
    let (small, large) = (bytes(300_000), bytes(20 * 1024 * 1024));
    let fault = |method, target, after, left| Fault {
        method,
        target,
        after,
        left,
    };
    let cases = [
        ("cut.bin", &small, fault("PUT ", "cut.bin", Some(50_000), 1)),
        ("mute.bin", &small, fault("PUT ", "mute.bin", None, 1)),
        (
            "part.bin",
            &large,
            fault("PUT ", "partNumber=2", Some(50_000), 3),
        ),
        ("end.bin", &large, fault("POST ", "uploadId=", None, 3)),
    ];
    for (name, data, fault) in cases {
        let source = root.path().join(name);
        let path = format!("/{name}");
        // First under a free name, then over what is there by now.
        for over in [false, true] {
            let what = format!("{name}, over {over}");
            let mut data = data.clone();
            data[0] = u8::from(over);
            std::fs::write(&source, &data).expect("write");
            *plan.lock().expect("the plan") = Some(fault.clone());
            let mut request = transfer(&source.display().to_string(), &format!("s3://{id}/"));
            if over {
                request.options.on_conflict = Some(ConflictChoice::Overwrite);
            }
            // Asked anything, it would wait and run out of time.
            run(&engine, Command::OpsMove(request)).await;
            let left = plan.lock().expect("the plan").take();
            assert!(left.is_some_and(|now| now.left < fault.left), "{what}");
            let mut stream = vfs.open_read(Path::new(&path)).await.expect("there");
            let mut there = Vec::new();
            stream.read_to_end(&mut there).await.expect("read");
            assert!(there == data, "{what}: {} bytes", there.len());
            assert!(!source.exists(), "{what}: moved");
        }
        vfs.remove_file(Path::new(&path)).await.expect("removed");
    }
}
