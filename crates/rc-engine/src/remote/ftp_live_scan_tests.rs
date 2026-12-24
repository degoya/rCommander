//! The virus check of a folder on a real FTP server (RC-130-65), once per server on plain FTP
//! (`ftp_live_tests.rs` has the set-up). Named `live_ftp_ops_*`: `scripts/live-servers/ftp/run.sh`
//! runs it with the operations.

use std::path::Path;

use rc_vfs::SetAttributes;

use super::live_tests::live_on;
use crate::{
    PanelId,
    test_support::server_scan::{LARGE, check_folder, put_files},
};

#[tokio::test]
#[ignore = "live: scripts/live-servers/ftp/run.sh"]
async fn live_ftp_ops_a_virus_check_of_a_folder() {
    let live = live_on(None, None, true).await;
    live.open(PanelId::Right).await.expect("the panel opens");
    let dir = format!("{}/scan-{}", live.env.home, std::process::id());
    let vfs = live.vfs().await;
    put_files(vfs.as_ref(), Path::new(&dir)).await;

    // Write-only: whoever asks for its content is refused, and the file would be "cannot be read"
    // in the place of "too large".
    let large = format!("{dir}/{LARGE}");
    let write_only = SetAttributes {
        mode: Some(0o200),
        readonly: None,
    };
    let closed = vfs.set_attributes(Path::new(&large), write_only).await;
    if closed.is_ok() && vfs.open_read(Path::new(&large)).await.is_err() {
        println!("the server hands out nothing of the large file");
    } else {
        println!("the large file stays readable here: that it is not asked for is not shown");
    }
    check_folder(live.engine(), &live.location(&dir)).await;
}
