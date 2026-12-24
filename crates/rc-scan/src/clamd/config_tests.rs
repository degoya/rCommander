use super::*;

fn limit(text: &str) -> u64 {
    parse(text).expect("understood").limit(false)
}

#[test]
fn the_smallest_limit_counts() {
    assert_eq!(limit(""), 100 * MIB);
    assert_eq!(limit("StreamMaxLength 25M\n"), 25 * MIB);
    assert_eq!(limit("StreamMaxLength 2G\nMaxFileSize 64M\n"), 64 * MIB);
    assert_eq!(
        limit("StreamMaxLength 2G\nMaxFileSize 0\nMaxScanSize 512K # small\n"),
        512 * 1024
    );
    // Without a limit of its own the engine still stops at MaxScanSize.
    assert_eq!(limit("StreamMaxLength 2G\nMaxFileSize 0\n"), 400 * MIB);
    // clamd takes nothing at all then.
    assert_eq!(limit("StreamMaxLength 0\n"), 0);
    assert_eq!(limit("MaxFileSize 50M\nMaxFileSize 10M\n"), 10 * MIB);
    assert_eq!(limit("MaxFileSize 0\nMaxFileSize 10M\n"), 10 * MIB);
}

#[test]
fn an_old_clamav_has_smaller_defaults() {
    let config = parse("MaxScanSize 200M\n").expect("understood");
    assert_eq!(config.limit(true), 25 * MIB);
    assert_eq!(config.limit(false), 100 * MIB);
}

#[test]
fn the_lines_that_matter_are_read() {
    let config = parse(
        "# A comment\nLocalSocket /run/clamav/clamd.ctl\n  TCPSocket 3310\nTCPAddr localhost\n\
         User clamav\nAlertExceedsMax yes\n",
    )
    .expect("understood");
    assert_eq!(config.socket, Some("/run/clamav/clamd.ctl".into()));
    assert_eq!(config.port, Some(3310));
    assert!(config.reports_limits);
    for text in [
        "",
        "AlertExceedsMax no",
        "#AlertExceedsMax yes",
        "AlertExceedsMax yes\nAlertExceedsMax no",
    ] {
        assert!(!parse(text).expect("understood").reports_limits, "{text:?}");
    }
}

#[test]
fn what_is_not_understood_is_no_configuration() {
    for text in [
        "Example",
        "MaxFileSize",
        "MaxFileSize many",
        "MaxFileSize 10T",
        "StreamMaxLength -1",
        "MaxScanSize 99999999999999999999G",
        "TCPSocket x",
    ] {
        assert_eq!(parse(text), None, "{text:?}");
    }
}

#[tokio::test]
async fn a_configuration_that_cannot_be_read_is_none() {
    let dir = tempfile::tempdir().expect("tempdir");
    assert_eq!(read(&dir.path().join("missing")).await, None);
    let path = dir.path().join("clamd.conf");
    std::fs::write(&path, vec![b'#'; MIB as usize + 1]).expect("writes");
    assert_eq!(read(&path).await, None);
    std::fs::write(&path, "MaxFileSize 1M\n").expect("writes");
    assert_eq!(read(&path).await.expect("read").limit(false), MIB);
}
