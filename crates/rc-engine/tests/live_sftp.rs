//! Live tests against real OpenSSH servers in Docker (RC-080-14): the engine without a window,
//! on Linux, doing what the owner's test lists check by hand on Windows - host keys, the SFTP
//! panel, copies in both directions and between servers, resume after a dropped connection and
//! after a restart, the `sudo -i` login script, `ssh.exec`, a locked vault; full-screen programs
//! in the SSH terminal (RC-060-03), keepalive and reconnect (RC-060-01), a folder of 100 000
//! entries (RC-060-02), servers that hang, drop or die mid-work (RC-080-04), a server file edited
//! through a watched copy and uploaded again (RC-110-01), a server's files as root (RC-120-78), a
//! folder of a server checked for viruses (RC-130-65), a key set up for the sign-in (RC-130-82), a
//! copy the server makes itself (RC-130-87), a growing log followed (RC-130-86).
//!
//! Every test is `#[ignore]` and needs the servers: `scripts/live-servers/sftp/run.sh` starts
//! them, runs `cargo nextest run --cargo-profile release-test -p rc-engine --features
//! rc-engine/test-support --test live_sftp --run-ignored only` and removes them.

mod live;

#[path = "live/faults.rs"]
mod faults;
#[path = "live/follow.rs"]
mod follow;
#[path = "live/key_setup.rs"]
mod key_setup;
#[path = "live/listing.rs"]
mod listing;
#[path = "live/panel.rs"]
mod panel;
#[path = "live/reconnect.rs"]
mod reconnect;
#[path = "live/remote.rs"]
mod remote;
// The test's editor is a shell script it writes; the live servers run on Linux.
#[cfg(unix)]
#[path = "live/remote_edit.rs"]
mod remote_edit;
#[path = "live/resume.rs"]
mod resume;
#[path = "live/root.rs"]
mod root;
// The scripted scanner needs the engine's `test-support`, which the script switches on.
#[cfg(feature = "test-support")]
#[path = "live/scan.rs"]
mod scan;
#[path = "live/server_copy.rs"]
mod server_copy;
#[path = "live/session.rs"]
mod session;
#[path = "live/shell.rs"]
mod shell;
#[path = "live/terminal.rs"]
mod terminal;
#[path = "live/terminal_files.rs"]
mod terminal_files;
#[path = "live/transfer.rs"]
mod transfer;
