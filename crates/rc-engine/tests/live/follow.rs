//! A growing log followed on a real OpenSSH server (RC-130-86): only what was added comes, a
//! rotated file is told from a grown one, and a lost session is waited for without a login. The
//! `follow` server belongs to this test, which drops its sessions and counts its logins.

use rc_engine::{
    Command, Engine, EngineError, Outcome,
    viewer::{Followed, Follower, Trouble},
};
use rc_vfs::{BackendId, VfsError, VfsPath};

use crate::live::{Live, connect_trusting, connection, engine, sftp, workdir};
use crate::live_or_skip;

const ROLE: &str = "follow";
const MIB: u64 = 1024 * 1024;

fn sh(live: &Live, command: &str) -> String {
    live.ctl(&["exec", ROLE, command])
}

/// The bytes the server's container sent so far.
fn sent(live: &Live) -> u64 {
    sh(live, "cat /sys/class/net/eth0/statistics/tx_bytes")
        .trim()
        .parse()
        .expect("a counter")
}

/// One look as the viewer makes it: through the backend that is open, never opening one.
async fn look(
    engine: &Engine,
    path: &VfsPath,
    follower: &Follower,
) -> Result<Followed, EngineError> {
    let vfs = engine.vfs_to_follow(path)?;
    Ok(follower.step(vfs).await?)
}

/// A person opens `folder` in a panel, which is what connects.
async fn opens(engine: &Engine, folder: &str) {
    let listing = engine
        .dispatch(Command::ListDir {
            panel: None,
            path: Some(sftp("live-follow", folder)),
        })
        .await;
    assert!(
        matches!(listing, Ok(Outcome::Listing { .. })),
        "{listing:?}"
    );
}

/// The last `len` bytes of the file as the viewer reads them.
async fn tail(follower: &Follower, len: usize) -> Vec<u8> {
    let window = follower.window();
    let from = window.size().saturating_sub(len as u64);
    window.read_at(from, len).await.expect("read")
}

fn grown(found: Result<Followed, EngineError>) -> Follower {
    match found {
        Ok(Followed::Grown(next)) => next,
        other => panic!("not grown: {other:?}"),
    }
}

fn restarted(found: Result<Followed, EngineError>) -> Follower {
    match found {
        Ok(Followed::Restarted(next)) => next,
        other => panic!("not another file: {other:?}"),
    }
}

#[tokio::test]
#[ignore = "needs the servers of scripts/live-servers/sftp/run.sh"]
async fn a_log_on_the_server_is_followed_by_its_growth_through_rotation_and_a_lost_session() {
    let live = live_or_skip!();
    let dir = workdir();
    let (engine, _db) = engine(dir.path()).await;
    let id = connection(&engine, &live, "live-follow", ROLE).await;
    connect_trusting(&engine, id).await;
    let folder = live.remote_dir(ROLE, "t-follow");
    let log = format!("{folder}/app.log");
    sh(
        &live,
        &format!(
            "yes 'an older line of the log' | head -c {} > '{log}'",
            100 * MIB
        ),
    );
    let path = VfsPath {
        backend: BackendId::Sftp {
            connection_id: id.0,
            root: false,
        },
        path: log.clone().into(),
    };

    opens(&engine, &folder).await;

    // A long file: neither opening nor growing brings it over.
    let before = sent(&live);
    let vfs = engine.vfs_to_follow(&path).expect("open");
    let mut follower = Follower::open(vfs, log.clone()).await.expect("followed");
    assert!(matches!(
        look(&engine, &path, &follower).await,
        Ok(Followed::Same)
    ));
    for turn in 0..5 {
        sh(&live, &format!("printf 'new line {turn}\\n' >> '{log}'"));
        follower = grown(look(&engine, &path, &follower).await);
        assert_eq!(
            tail(&follower, 11).await,
            format!("new line {turn}\n").as_bytes()
        );
    }
    let crossed = sent(&live) - before;
    assert!(crossed < 8 * MIB, "{crossed} bytes for five short lines");

    // Half a character, and its other half.
    sh(&live, &format!("printf 'gr\\303' >> '{log}'"));
    follower = grown(look(&engine, &path, &follower).await);
    sh(&live, &format!("printf '\\274n\\n' >> '{log}'"));
    follower = grown(look(&engine, &path, &follower).await);
    assert_eq!(tail(&follower, 6).await, "gr\u{fc}n\n".as_bytes());

    // Truncated; then replaced by a longer one; then away and made again.
    sh(&live, &format!("printf 'after truncation\\n' > '{log}'"));
    follower = restarted(look(&engine, &path, &follower).await);
    assert_eq!(tail(&follower, 64).await, b"after truncation\n");
    sh(
        &live,
        &format!("mv '{log}' '{log}.1' && printf 'another file, and a longer one\\n' > '{log}'"),
    );
    follower = restarted(look(&engine, &path, &follower).await);
    assert_eq!(
        tail(&follower, 64).await,
        b"another file, and a longer one\n"
    );
    sh(&live, &format!("rm '{log}'"));
    let away = look(&engine, &path, &follower).await.expect_err("gone");
    assert!(
        matches!(away, EngineError::Vfs(VfsError::NotFound { .. })),
        "{away:?}"
    );
    assert_eq!(Trouble::of(&away), Trouble::Missing);
    sh(&live, &format!("printf 'made again\\n' > '{log}'"));
    follower = restarted(look(&engine, &path, &follower).await);

    // The session drops: the text stays, nobody logs in, however often it looks.
    let logins = live.userauth_requests(ROLE);
    live.ctl(&["kill-sessions", ROLE]);
    sh(&live, &format!("printf 'written meanwhile\\n' >> '{log}'"));
    for _ in 0..5 {
        let lost = look(&engine, &path, &follower)
            .await
            .expect_err("no session");
        assert_eq!(Trouble::of(&lost), Trouble::Lost, "{lost:?}");
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    }
    assert_eq!(tail(&follower, 64).await, b"made again\n");
    assert_eq!(live.userauth_requests(ROLE), logins, "no login by itself");

    // A person is back on the server: it goes on where it was.
    opens(&engine, &folder).await;
    follower = grown(look(&engine, &path, &follower).await);
    assert_eq!(
        tail(&follower, 64).await,
        b"made again\nwritten meanwhile\n"
    );
}
