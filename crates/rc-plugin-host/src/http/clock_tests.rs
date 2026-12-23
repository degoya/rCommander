use super::Timestamp;

/// Moments worked out with Python's `calendar.timegm`.
#[test]
fn a_moment_reads_as_aws_signs_it() {
    for (seconds, amz) in [
        (0, "19700101T000000Z"),
        (951_782_400, "20000229T000000Z"),
        (1_369_353_600, "20130524T000000Z"),
        (1_440_938_160, "20150830T123600Z"),
        (1_798_761_599, "20261231T235959Z"),
        (4_107_542_400, "21000301T000000Z"),
    ] {
        assert_eq!(Timestamp(seconds).amz(), amz);
        assert_eq!(Timestamp(seconds).day(), amz[..8]);
    }
}

#[test]
fn a_date_header_is_read_and_anything_else_is_none() {
    for (text, seconds) in [
        ("Fri, 24 May 2013 00:00:00 GMT", 1_369_353_600),
        ("Tue, 29 Feb 2000 00:00:00 GMT", 951_782_400),
        ("Sun, 30 Aug 2015 12:36:00 GMT", 1_440_938_160),
        ("Thu, 01 Jan 1970 00:00:00 GMT", 0),
    ] {
        assert_eq!(
            Timestamp::from_http_date(text),
            Some(Timestamp(seconds)),
            "{text}"
        );
    }
    for text in [
        "",
        "Fri",
        "Fri, 24 May 2013",
        "Fri, 24 Mai 2013 00:00:00 GMT",
        "Fri, 99 May 2013 00:00:00 GMT",
        "Fri, 24 May 0000 00:00:00 GMT",
        "Fri, 24 May 2013 00:00:00 CEST",
        "Fri, 24 May 2013 00:00:00:00 GMT",
        "Fri, +4 May 2013 00:00:00 GMT",
        "2013-05-24T00:00:00Z",
    ] {
        assert_eq!(Timestamp::from_http_date(text), None, "{text}");
    }
}
