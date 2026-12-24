//! What a secret source lent, when another version of it runs or one is removed (RC-130-30).

use rc_plugin_host::{installed, testbed::secrets::LENT};

use super::test_setup::{ID, Setup};
use crate::{Command, ConnectionKind};

/// The source as 1.0.0 and 1.1.0, the later one running, with one lease held out.
async fn updated() -> Setup {
    let setup = Setup::lending(LENT, ConnectionKind::Ssh, 22).await;
    setup.install("1.1.0").await;
    setup.engine.start_plugins().await.expect("a start");
    setup.secret(true).await.expect("lent");
    assert_eq!((setup.moves(), setup.held()), ((1, 0), 1));
    setup
}

fn remove(version: &str) -> Command {
    Command::RemovePlugin {
        id: ID.to_owned(),
        version: version.to_owned(),
    }
}

/// An old version lent nothing: its removal leaves the leases alone, and so does one that is
/// refused. The version that runs takes them back before it goes.
#[tokio::test]
async fn only_the_running_version_takes_its_leases_back_when_it_is_removed() {
    let setup = updated().await;
    setup.run(remove("1.0.0")).await;
    assert_eq!((setup.moves(), setup.held()), ((1, 0), 1), "an old version");

    let refused = setup.engine.dispatch(remove("9.9.9")).await;
    assert_eq!(
        refused.expect_err("not installed").code(),
        "plugin_not_found"
    );
    let data = setup.engine.plugins_data_dir().expect("attached");
    let running = installed::list(data).expect("listed").remove(0);
    assert_eq!(running.manifest.version, "1.1.0");
    let held = installed::hold(&running.version_dir);
    let refused = setup.engine.dispatch(remove("1.1.0")).await;
    assert_eq!(refused.expect_err("in use").code(), "plugin_version_in_use");
    assert_eq!((setup.moves(), setup.held()), ((1, 0), 1), "refused");
    drop(held);

    setup.run(remove("1.1.0")).await;
    assert_eq!((setup.moves(), setup.held()), ((1, 1), 0));
    assert_eq!(setup.engine.inner.remotes.leases.returns.owed(), 0);
}

/// The version that lent takes its leases back before the previous one runs.
#[tokio::test]
async fn a_rollback_takes_the_leases_back_first() {
    let setup = updated().await;
    let rollback = Command::RollbackPlugin { id: ID.to_owned() };
    setup.run(rollback).await;
    assert_eq!((setup.moves(), setup.held()), ((1, 1), 0));
    assert_eq!(setup.engine.inner.remotes.leases.returns.owed(), 0);
}
