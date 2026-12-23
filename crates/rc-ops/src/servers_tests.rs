use super::{JobServers, moved};

fn servers(source: Option<&str>, target: Option<&str>) -> JobServers {
    JobServers {
        source: source.map(str::to_owned),
        target: target.map(str::to_owned),
    }
}

#[test]
fn only_a_server_known_to_be_another_one_has_moved() {
    assert!(moved(Some("a"), Some("b")));
    assert!(!moved(Some("a"), Some("a")));
    assert!(!moved(Some("a"), None));
    assert!(!moved(None, Some("b")));
}

#[test]
fn a_job_compares_both_of_its_sides() {
    let began = servers(Some("a"), Some("b"));
    assert!(began.still(&began).is_ok());
    for now in [servers(Some("x"), Some("b")), servers(Some("a"), Some("x"))] {
        let error = began.still(&now).expect_err("another server");
        assert_eq!(error.code(), "server_moved");
    }
    // A record from before servers were named is compared with nothing.
    assert!(JobServers::default().still(&began).is_ok());
}
