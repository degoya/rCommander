use super::*;

#[test]
fn a_listing_time_is_the_contracts() {
    let cases = [
        ("2009-10-12T17:50:30.000Z", "2009-10-12T17:50:30+00:00"),
        ("2009-10-12T17:50:30Z", "2009-10-12T17:50:30+00:00"),
        ("2009-10-12T17:50:30.120Z", "2009-10-12T17:50:30.12+00:00"),
        ("2009-10-12T17:50:30+00:00", "2009-10-12T17:50:30+00:00"),
    ];
    for (text, wanted) in cases {
        assert_eq!(from_listing(text).as_deref(), Some(wanted), "{text}");
    }
}

#[test]
fn a_header_time_is_the_contracts() {
    assert_eq!(
        from_header("Mon, 12 Oct 2009 17:50:30 GMT").as_deref(),
        Some("2009-10-12T17:50:30+00:00")
    );
}

#[test]
fn what_is_no_time_is_none() {
    for text in [
        "",
        "yesterday",
        "2009-10-12",
        "2009-10-12T17:50:30",
        "2009-10-12T17:50:3xZ",
    ] {
        assert_eq!(from_listing(text), None, "{text}");
    }
    for text in [
        "",
        "Mon, 12 Okt 2009 17:50:30 GMT",
        "Mon, 12 Oct 2009 17:50:30 CET",
        "Mon, 12 Oct",
    ] {
        assert_eq!(from_header(text), None, "{text}");
    }
}
