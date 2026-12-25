use std::sync::Arc;

use super::caught;

#[tokio::test]
async fn a_result_comes_through_and_a_panic_after_a_wait_is_caught() {
    let fine = caught(async {
        tokio::task::yield_now().await;
        7
    });
    assert_eq!(fine.await.expect("no panic"), 7);

    let owned = Arc::new(());
    let held = Arc::clone(&owned);
    let died = caught(async move {
        let _held = held;
        tokio::task::yield_now().await;
        panic!("a test panic");
    });
    assert!(died.await.is_err());
    assert_eq!(Arc::strong_count(&owned), 1, "what it owned is let go");
}
