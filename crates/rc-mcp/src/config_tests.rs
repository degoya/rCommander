use rc_db::Db;
use rc_engine::settings::{is_protected, setting};

use super::*;

#[test]
fn the_keys_are_protected_schema_rows() {
    for key in [ENABLED_KEY, PORT_KEY] {
        assert!(setting(key).is_some_and(|spec| spec.protected), "{key}");
    }
    for key in [crate::TOKEN_KEY, crate::POLICY_KEY] {
        assert!(is_protected(key), "{key}");
    }
}

#[tokio::test]
async fn unset_means_on_with_any_port() {
    let db = Db::open_in_memory().await.expect("db");
    assert!(enabled(&db).await);
    assert_eq!(port(&db).await, 0);
}

#[tokio::test]
async fn stored_values_count_and_bad_ones_fall_back() {
    let db = Db::open_in_memory().await.expect("db");
    db.set(ENABLED_KEY, &false).await.expect("stored");
    db.set(PORT_KEY, &4711).await.expect("stored");
    assert!(!enabled(&db).await);
    assert_eq!(port(&db).await, 4711);

    db.set(ENABLED_KEY, "no").await.expect("stored");
    db.set(PORT_KEY, &70_000).await.expect("stored");
    assert!(enabled(&db).await, "a bad switch reads as its default");
    assert_eq!(port(&db).await, 0, "a port out of range reads as any");
}

/// RC-130-50: the refusals name the settings page as the window does.
#[test]
fn the_refusals_name_the_page_by_its_title() {
    let texts: serde_json::Value =
        serde_json::from_str(include_str!("../../rcommander/locales/en.json")).expect("json");
    let page = format!(
        "{} > {}",
        texts["settings.title"].as_str().expect("a title"),
        texts["settings.page.mcp"].as_str().expect("a page")
    );
    assert_eq!(SETTINGS_PAGE, page);
    assert!(DISABLED_MESSAGE.ends_with(&page), "{DISABLED_MESSAGE}");
}
