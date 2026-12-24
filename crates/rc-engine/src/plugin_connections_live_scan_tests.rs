//! The virus check of a folder in a real bucket, through the bundled S3 plugin (RC-130-65).

use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use rc_vfs::{BackendId, VfsPath};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::{TcpListener, TcpStream},
};

use super::{S3, connected_at, names, var};
use crate::test_support::server_scan::{check_folder, put_files};

/// A way to the server at `address` that counts the bytes the server sends: its address and the
/// count.
async fn counted(address: &str) -> (String, Arc<AtomicU64>) {
    let server = address.strip_prefix("http://").expect("plain HTTP");
    let server = server.trim_end_matches('/').to_owned();
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let port = listener.local_addr().expect("bound").port();
    let count = Arc::new(AtomicU64::new(0));
    let sent = Arc::clone(&count);
    tokio::spawn(async move {
        while let Ok((near, _)) = listener.accept().await {
            let Ok(far) = TcpStream::connect(&server).await else {
                continue;
            };
            let sent = Arc::clone(&sent);
            tokio::spawn(async move {
                let (mut from_near, mut to_near) = near.into_split();
                let (mut from_far, mut to_far) = far.into_split();
                let up = async {
                    let _ = tokio::io::copy(&mut from_near, &mut to_far).await;
                    let _ = to_far.shutdown().await;
                };
                let down = async {
                    let mut part = vec![0_u8; 16 * 1024];
                    while let Ok(read) = from_far.read(&mut part).await {
                        sent.fetch_add(read as u64, Ordering::SeqCst);
                        if read == 0 || to_near.write_all(&part[..read]).await.is_err() {
                            break;
                        }
                    }
                    let _ = to_near.shutdown().await;
                };
                tokio::join!(up, down);
            });
        }
    });
    (format!("http://127.0.0.1:{port}"), count)
}

/// Neither the question nor the check loads the file over the limit: the server sends less than a
/// fiftieth of it.
#[tokio::test]
#[ignore = "needs the server of scripts/live-servers/s3/run.sh"]
async fn a_virus_check_of_a_folder_in_a_bucket() {
    let Some(address) = var("URL") else {
        eprintln!("skipped: no server (scripts/live-servers/s3/run.sh starts one)");
        return;
    };
    let (address, sent) = counted(&address).await;
    let (_root, engine, id) = connected_at(&address).await;
    names(&engine, &format!("s3://{id}/")).await;
    let folder = VfsPath {
        backend: BackendId::Plugin {
            plugin: S3.to_owned(),
            connection_id: Some(id.0),
        },
        path: "/scan-check".into(),
    };
    let vfs = engine.vfs(&folder).expect("the bucket");
    put_files(vfs.as_ref(), Path::new("/scan-check")).await;

    let before = sent.load(Ordering::SeqCst);
    check_folder(&engine, &format!("s3://{id}/scan-check")).await;
    let loaded = sent.load(Ordering::SeqCst) - before;
    assert!((1..64 * 1024).contains(&loaded), "{loaded} bytes came");
}
