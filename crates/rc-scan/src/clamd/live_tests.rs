//! Against a real clamd in a container: `scripts/live-servers/clamd/run.sh` starts it, names its
//! folder in `RC_LIVE_CLAMD_DIR` and writes the limits these tests count on into its `clamd.conf`.

use std::{
    io::{Cursor, Write},
    path::PathBuf,
    sync::Arc,
};

use zip::{AesMode, ZipWriter, write::SimpleFileOptions};

use super::{Address, Clamd, Places, UNKNOWN_LIMIT};
use crate::{Reason, Sample, Scanned, Scanner, test_pattern};

const MIB: usize = 1024 * 1024;

fn folder() -> PathBuf {
    std::env::var_os("RC_LIVE_CLAMD_DIR")
        .expect("RC_LIVE_CLAMD_DIR: run scripts/live-servers/clamd/run.sh")
        .into()
}

/// The program's own way, but for where the configuration lies.
fn clamd() -> Clamd {
    let places = Places {
        configs: vec![folder().join("clamd.conf")],
        sockets: Vec::new(),
        ..Places::default()
    };
    Clamd::with_places(None, 100 * MIB as u64, places)
}

/// The same clamd, its configuration unknown.
fn without_config() -> Clamd {
    let places = Places {
        configs: Vec::new(),
        sockets: Vec::new(),
        ..Places::default()
    };
    let address = Address::Unix(folder().join("clamd.sock"));
    Clamd::with_places(Some(address), 100 * MIB as u64, places)
}

async fn scan(clamd: &Clamd, bytes: Vec<u8>) -> Scanned {
    clamd
        .scan(Sample {
            name: "x".to_owned(),
            unit: 1,
            bytes: Arc::new(bytes),
        })
        .await
}

/// A zip of `bytes`, encrypted when `password` is given.
fn zipped(bytes: &[u8], password: Option<&'static str>) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let mut options = SimpleFileOptions::default();
    if let Some(password) = password {
        options = options.with_aes_encryption(AesMode::Aes256, password);
    }
    zip.start_file("inner.txt", options).expect("an entry");
    zip.write_all(bytes).expect("writes");
    zip.finish().expect("a zip").into_inner()
}

#[tokio::test]
#[ignore = "needs clamd: scripts/live-servers/clamd/run.sh"]
async fn a_finding_and_none() {
    let clamd = clamd();
    let found = scan(&clamd, test_pattern()).await;
    assert!(
        matches!(&found, Scanned::Found { name: Some(name), policy: false }
            if name.contains("Rc.Test.Pattern")),
        "{found:?}"
    );
    let inside = scan(&clamd, zipped(&test_pattern(), None)).await;
    assert!(matches!(inside, Scanned::Found { .. }), "{inside:?}");
    let harmless = b"A harmless text.\n".repeat(1000);
    assert_eq!(scan(&clamd, harmless).await, Scanned::Clear);
}

#[tokio::test]
#[ignore = "needs clamd: scripts/live-servers/clamd/run.sh"]
async fn info_reads_version_and_limits() {
    let info = clamd().info().await.expect("a scanner");
    assert_eq!(info.name, "ClamAV");
    assert!(info.version.is_some());
    assert_eq!(info.limit, MIB as u64);
    assert!(!info.silent_limits);
    let info = without_config().info().await.expect("a scanner");
    assert_eq!(info.limit, UNKNOWN_LIMIT);
    assert!(info.silent_limits);
}

#[tokio::test]
#[ignore = "needs clamd: scripts/live-servers/clamd/run.sh"]
async fn a_content_over_a_limit_is_not_checked() {
    // Over MaxFileSize: this client sends nothing; one that does not know the limit is told.
    let over_file = vec![b'x'; MIB + MIB / 2];
    assert_eq!(
        scan(&clamd(), over_file.clone()).await,
        Scanned::Unchecked(Reason::TooLarge)
    );
    let clamd = without_config();
    assert_eq!(
        scan(&clamd, over_file).await,
        Scanned::Unchecked(Reason::ScannerLimit)
    );
    // Over StreamMaxLength.
    assert_eq!(
        scan(&clamd, vec![b'x'; 5 * MIB]).await,
        Scanned::Unchecked(Reason::TooLarge)
    );
}

#[tokio::test]
#[ignore = "needs clamd: scripts/live-servers/clamd/run.sh"]
async fn an_encrypted_zip_is_not_checked() {
    let zip = zipped(b"A harmless text.", Some("password"));
    assert_eq!(
        scan(&clamd(), zip).await,
        Scanned::Unchecked(Reason::Encrypted)
    );
}
