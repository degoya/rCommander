//! A lock, here or in another process, and a cancelled question win over the keychain's answer.

use super::*;

/// The one try of `window`, running until the keychain answers, a second later.
async fn asking(profile: &Profile, window: &Window) -> tokio::task::JoinHandle<SystemOpening> {
    let before = profile.keychain.reads();
    profile.keychain.slow.store(1, Ordering::Relaxed);
    let attempt = window.engine.system_attempt().expect("the one try");
    let running = tokio::spawn(attempt.run());
    while profile.keychain.reads() == before {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    running
}

/// A person who locks - or a locked screen - before anything was open, or while the keychain still
/// asks, gets the question for the master password, in every window.
#[tokio::test]
async fn a_lock_before_the_first_opening_ends_the_try_everywhere() {
    let profile = Profile::switched_on().await;
    let (one, two) = (profile.start().await, profile.start().await);
    let before = one.db.vault_locks().await.expect("read");
    one.run(Command::LockVault).await;
    assert!(one.engine.system_attempt().is_none());
    one.counted(before + 1).await;
    assert_eq!(two.open().await, SystemOpening::Refused);
    assert_eq!(profile.keychain.reads(), 0);

    let window = profile.start().await;
    let running = asking(&profile, &window).await;
    window.run(Command::LockVault).await;
    assert_eq!(running.await.expect("ran"), SystemOpening::Refused);
    assert_eq!(window.state(), Kind::Locked);
}

/// A vault opened and locked while the keychain still asks the person stays locked.
#[tokio::test]
async fn a_late_answer_opens_no_vault_locked_meanwhile() {
    let profile = Profile::switched_on().await;
    let window = profile.start().await;
    let running = asking(&profile, &window).await;
    window
        .run(Command::UnlockVault {
            password: MASTER.into(),
        })
        .await;
    window.run(Command::LockVault).await;
    assert_eq!(running.await.expect("ran"), SystemOpening::Refused);
    assert_eq!(window.state(), Kind::Locked);
}

/// Another window locks while the keychain still asks for this one.
#[tokio::test]
async fn a_lock_elsewhere_while_the_keychain_asks_wins() {
    let profile = Profile::switched_on().await;
    let (one, two) = (profile.start().await, profile.start().await);
    let before = one.db.vault_locks().await.expect("read");
    let running = asking(&profile, &two).await;
    one.run(Command::LockVault).await;
    one.counted(before + 1).await;
    assert_eq!(running.await.expect("ran"), SystemOpening::Refused);
    assert_eq!(two.state(), Kind::Locked);
}

/// `rcommander mcp` never opens the vault this way, but a lock there counts as any other.
#[tokio::test]
async fn a_lock_without_a_window_ends_the_try() {
    let profile = Profile::switched_on().await;
    let window = profile.start().await;
    let headless = profile.headless().await;
    headless.run(Command::LockVault).await;
    headless.engine.vault_locks_counted().await;
    assert_eq!(window.open().await, SystemOpening::Refused);
    assert_eq!(profile.keychain.reads(), 0);
}

#[tokio::test]
async fn an_answer_to_a_cancelled_question_opens_nothing() {
    let profile = Profile::switched_on().await;
    let window = profile.start().await;
    window.engine.drop_system_attempt();
    let running = asking(&profile, &window).await;
    window.engine.drop_system_attempt();
    assert_eq!(running.await.expect("ran"), SystemOpening::Refused);
    assert_eq!(window.state(), Kind::Locked);
    assert!(window.engine.system_unlock_on(), "it stays on");
}
