use serde_json::json;

use super::{address, *};
use crate::settings::{SETTINGS, is_protected, setting};

/// The owner's decisions (2026-12-24): off as delivered, 100 MiB a file and at most 1 GiB, and only
/// a person changes any of it.
#[test]
fn the_check_is_off_and_every_setting_is_a_persons() {
    for (key, default) in [
        (SCAN_ENABLED_KEY, json!(false)),
        (SCAN_MAX_FILE_KEY, json!(100)),
        (SCAN_CLAMD_ADDRESS_KEY, json!("")),
        (SCAN_AFTER_EXTRACT_KEY, json!(false)),
        (SCAN_AFTER_DOWNLOAD_KEY, json!(false)),
    ] {
        assert_eq!(setting(key).expect("a row").default_value(), default);
        assert!(is_protected(key), "{key}");
    }
    let rows = SETTINGS.iter().filter(|spec| spec.key.starts_with("scan."));
    assert_eq!(rows.count(), 5);
    for (mib, fits) in [(0, false), (1, true), (1024, true), (1025, false)] {
        assert_eq!(MAX_FILE.check(&json!(mib)).is_ok(), fits, "{mib}");
    }
}

#[test]
fn an_address_is_one_of_this_computer() {
    assert_eq!(address("  ").as_deref(), Some(""));
    for elsewhere in [
        "192.0.2.1:3310",
        "clamd.example",
        "relative/clamd.ctl",
        "0.0.0.0",
    ] {
        assert_eq!(address(elsewhere), None, "{elsewhere}");
    }
    let own = [
        ("unix:/run/clamav/clamd.ctl", "/run/clamav/clamd.ctl"),
        ("127.0.0.1", "127.0.0.1:3310"),
        ("[::1]:3311", "[::1]:3311"),
    ];
    for (typed, kept) in own {
        assert_eq!(address(typed).as_deref(), cfg!(unix).then_some(kept));
    }
}
