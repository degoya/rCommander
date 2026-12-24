use super::*;

#[test]
fn one_updater_at_a_time() {
    let data = tempfile::tempdir().expect("tempdir");
    assert!(!updater_running(data.path()));
    let held = UpdaterLock::acquire(data.path())
        .expect("lock")
        .expect("free");
    assert!(updater_running(data.path()));
    assert!(UpdaterLock::acquire(data.path()).expect("lock").is_none());
    drop(held);
    assert!(!updater_running(data.path()));
}

/// The updater waits for the last window; windows share the lock among themselves.
#[test]
fn the_updater_waits_until_no_window_holds_the_instance_lock() {
    let data = tempfile::tempdir().expect("tempdir");
    let first = InstanceLock::share(data.path())
        .expect("lock")
        .expect("free");
    let second = InstanceLock::share(data.path())
        .expect("lock")
        .expect("shared");
    assert!(!InstanceLock::wait_until_free(data.path(), Duration::ZERO).expect("wait"));
    drop(first);
    assert!(!InstanceLock::wait_until_free(data.path(), Duration::ZERO).expect("wait"));
    drop(second);
    assert!(InstanceLock::wait_until_free(data.path(), Duration::ZERO).expect("wait"));
    // Let go again at once: the new window takes its share.
    assert!(InstanceLock::share(data.path()).expect("lock").is_some());
}

/// Headless servers share the database lock among themselves and with no window (RC-080-69).
#[test]
fn the_database_is_free_only_without_a_window_and_a_headless_server() {
    let data = tempfile::tempdir().expect("tempdir");
    assert!(database_free(data.path(), Duration::ZERO).expect("wait"));
    let first = DatabaseLock::share(data.path())
        .expect("lock")
        .expect("free");
    let second = DatabaseLock::share(data.path())
        .expect("lock")
        .expect("shared");
    // The updater's own wait for the windows is not held up by a server.
    assert!(InstanceLock::wait_until_free(data.path(), Duration::ZERO).expect("wait"));
    assert!(!database_free(data.path(), Duration::ZERO).expect("wait"));
    drop(first);
    assert!(!database_free(data.path(), Duration::ZERO).expect("wait"));
    drop(second);
    assert!(database_free(data.path(), Duration::ZERO).expect("wait"));
}

/// Starts act on the journal one at a time (RC-120-91).
#[test]
fn a_second_start_waits_for_its_turn() {
    let data = tempfile::tempdir().expect("tempdir");
    let turn = RecoveryLock::wait(data.path()).expect("turn");
    let probe = open(data.path(), RECOVERY_LOCK_FILE).expect("open");
    assert!(matches!(
        probe.try_lock(),
        Err(fs::TryLockError::WouldBlock)
    ));
    drop(turn);
    drop(RecoveryLock::wait(data.path()).expect("free again"));
}

/// RC-130-24: the database is one process's alone only without a window and a headless server,
/// and for as long as it is held neither gets a share.
#[test]
fn the_database_is_held_alone_until_it_is_let_go() {
    let data = tempfile::tempdir().expect("tempdir");
    let window = InstanceLock::share(data.path())
        .expect("lock")
        .expect("free");
    assert!(
        DatabaseAlone::acquire(data.path(), Duration::ZERO)
            .expect("lock")
            .is_none()
    );
    drop(window);
    let server = DatabaseLock::share(data.path())
        .expect("lock")
        .expect("free");
    assert!(
        DatabaseAlone::acquire(data.path(), Duration::ZERO)
            .expect("lock")
            .is_none()
    );
    // The refused try left nothing locked.
    assert!(InstanceLock::share(data.path()).expect("lock").is_some());
    drop(server);

    let alone = DatabaseAlone::acquire(data.path(), Duration::ZERO)
        .expect("lock")
        .expect("free");
    assert!(InstanceLock::share(data.path()).expect("lock").is_none());
    assert!(DatabaseLock::share(data.path()).expect("lock").is_none());
    let holder = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        drop(alone);
    });
    let wait = Duration::from_secs(30);
    assert!(
        DatabaseLock::share_within(data.path(), wait)
            .expect("lock")
            .is_some()
    );
    assert!(
        InstanceLock::share_within(data.path(), wait)
            .expect("lock")
            .is_some()
    );
    holder.join().expect("holder");
}
