//! A copy within one OpenSSH server is made by the server (RC-130-87, `copy-data`): the bytes that
//! went through the container's network say so. The role `many` has no other test that moves files.

use std::time::Duration;

use rc_engine::{Command, JobOptions};

use crate::live::{
    Live, completed, connect_trusting, connection, engine, finished, sftp, transfer, workdir,
};
use crate::live_or_skip;

const LONG: Duration = Duration::from_secs(240);
const ROLE: &str = "many";
const MIB: u64 = 1024 * 1024;

/// The bytes the server's container received and sent so far.
fn traffic(live: &Live) -> u64 {
    let counters = "cat /sys/class/net/eth0/statistics/rx_bytes \
        /sys/class/net/eth0/statistics/tx_bytes";
    live.ctl(&["exec", ROLE, counters])
        .lines()
        .map(|line| line.trim().parse::<u64>().expect("a counter"))
        .sum()
}

/// `<dir>/<name>` of `mib` MiB of random bytes with an old time and rights of its own.
fn make(live: &Live, path: &str, mib: u64) {
    live.ctl(&[
        "exec",
        ROLE,
        &format!(
            "dd if=/dev/urandom of='{path}' bs=1M count={mib} 2> /dev/null \
             && chmod 640 '{path}' && chown tester:tester '{path}' && touch -d @1600000000 '{path}'"
        ),
    ]);
}

#[tokio::test]
#[ignore = "needs the servers of scripts/live-servers/sftp/run.sh"]
async fn a_copy_within_the_server_does_not_cross_the_line_unless_it_is_switched_off() {
    let live = live_or_skip!();
    let dir = workdir();
    let (engine, _db) = engine(dir.path()).await;
    let id = connection(&engine, &live, "live-many", ROLE).await;
    connect_trusting(&engine, id).await;
    let mine = live.remote_dir(ROLE, "t-server-copy");
    let source = format!("{mine}/big.bin");
    make(&live, &source, 200);
    let digest = live.remote_sha256(ROLE, &source);

    for on_server in [true, false] {
        engine
            .dispatch(Command::SetSetting {
                key: "transfers.copy_on_server".into(),
                value: serde_json::json!(on_server),
            })
            .await
            .expect("stored");
        let target = live.remote_dir(ROLE, &format!("t-server-copy-{on_server}"));
        let before = traffic(&live);
        let copying = transfer(
            &engine,
            vec![sftp("live-many", &source)],
            sftp("live-many", &target),
            JobOptions::default(),
            false,
        )
        .await;
        completed(&finished(&engine, copying, LONG).await);
        let crossed = (traffic(&live) - before) / MIB;
        if on_server {
            // A listing of the 100 000 entries may run beside this test.
            assert!(crossed < 100, "{crossed} MiB went over the line");
        } else {
            assert!(crossed >= 400, "only {crossed} MiB: there and back again");
        }
        assert_eq!(live.remote_names(ROLE, &target), ["big.bin"]);
        let copy = format!("{target}/big.bin");
        assert_eq!(live.remote_sha256(ROLE, &copy), digest);
        let kept = live.ctl(&["exec", ROLE, &format!("stat -c '%Y %a %U' '{copy}'")]);
        assert_eq!(kept.trim(), "1600000000 640 tester", "{on_server}");
    }
}

/// `/dev/shm` is a file system of its own in every container.
#[tokio::test]
#[ignore = "needs the servers of scripts/live-servers/sftp/run.sh"]
async fn a_move_onto_another_file_system_of_the_server_is_a_copy_there() {
    let live = live_or_skip!();
    let dir = workdir();
    let (engine, _db) = engine(dir.path()).await;
    let id = connection(&engine, &live, "live-many", ROLE).await;
    connect_trusting(&engine, id).await;
    let mine = live.remote_dir(ROLE, "t-server-move");
    let source = format!("{mine}/moved.bin");
    make(&live, &source, 20);
    let digest = live.remote_sha256(ROLE, &source);
    let target = "/dev/shm/t-server-move";
    live.ctl(&[
        "exec",
        ROLE,
        &format!("rm -rf {target} && mkdir {target} && chown tester:tester {target}"),
    ]);

    let moving = transfer(
        &engine,
        vec![sftp("live-many", &source)],
        sftp("live-many", target),
        JobOptions::default(),
        true,
    )
    .await;
    completed(&finished(&engine, moving, LONG).await);
    assert_eq!(live.remote_names(ROLE, target), ["moved.bin"]);
    assert_eq!(
        live.remote_sha256(ROLE, &format!("{target}/moved.bin")),
        digest
    );
    assert!(!live.remote_exists(ROLE, &source), "the source is gone");
}
