//! AWS Signature Version 4 for the live tests. curl can sign too, but curl 8.5 (Ubuntu 24.04) sorts
//! `x-amz-copy-source-if-match` before `x-amz-copy-source`, and the server refuses that copy.

use std::fmt::Write as _;
use std::time::{SystemTime, UNIX_EPOCH};

use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};

use crate::host::Server;

/// The headers that sign a request for `url` (path and query) at `host`, with `headers` beside them.
pub fn headers(
    server: &Server,
    (method, host, url): (&str, &str, &str),
    headers: &[(String, String)],
    body: &[u8],
) -> Vec<(String, String)> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("after 1970")
        .as_secs();
    signed(server, (method, host, url), headers, body, &stamp(now))
}

fn signed(
    server: &Server,
    (method, host, url): (&str, &str, &str),
    headers: &[(String, String)],
    body: &[u8],
    time: &str,
) -> Vec<(String, String)> {
    let hash = hex::encode(Sha256::digest(body));
    let mut added = vec![
        ("x-amz-content-sha256".to_owned(), hash.clone()),
        ("x-amz-date".to_owned(), time.to_owned()),
    ];
    let mut named: Vec<(String, &str)> = headers
        .iter()
        .chain(&added)
        .map(|(name, value)| (name.to_ascii_lowercase(), value.trim()))
        .filter(|(name, _)| name.starts_with("x-amz-"))
        .collect();
    named.push(("host".to_owned(), host));
    // By the name alone: a name comes before a longer one that begins with it.
    named.sort();
    let names: Vec<&str> = named.iter().map(|(name, _)| name.as_str()).collect();
    let names = names.join(";");

    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let mut query: Vec<String> = query
        .split('&')
        .filter(|part| !part.is_empty())
        .map(|part| match part.contains('=') {
            true => part.to_owned(),
            false => format!("{part}="),
        })
        .collect();
    query.sort();
    let mut request = format!("{method}\n{path}\n{}\n", query.join("&"));
    for (name, value) in &named {
        writeln!(request, "{name}:{value}").expect("a string takes it");
    }
    write!(request, "\n{names}\n{hash}").expect("a string takes it");

    let day = &time[..8];
    let scope = format!("{day}/{}/s3/aws4_request", server.region);
    let request = hex::encode(Sha256::digest(request.as_bytes()));
    let text = format!("AWS4-HMAC-SHA256\n{time}\n{scope}\n{request}");
    let mut key = format!("AWS4{}", server.secret).into_bytes();
    for part in [day, server.region.as_str(), "s3", "aws4_request"] {
        key = mac(&key, part);
    }
    let signature = hex::encode(mac(&key, &text));
    added.push((
        "authorization".to_owned(),
        format!(
            "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={names}, Signature={signature}",
            server.key
        ),
    ));
    added
}

fn mac(key: &[u8], text: &str) -> Vec<u8> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("a key of any length");
    mac.update(text.as_bytes());
    mac.finalize().into_bytes().to_vec()
}

/// `20130524T000000Z` for seconds since 1970 (days to a date: Howard Hinnant's `civil_from_days`).
fn stamp(seconds: u64) -> String {
    let (days, rest) = (seconds / 86_400 + 719_468, seconds % 86_400);
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let from_march = (5 * day + 2) / 153;
    let date = day - (153 * from_march + 2) / 5 + 1;
    let month = if from_march < 10 {
        from_march + 3
    } else {
        from_march - 9
    };
    let year = year + era * 400 + u64::from(month <= 2);
    let (hour, minute, second) = (rest / 3600, rest / 60 % 60, rest % 60);
    format!("{year:04}{month:02}{date:02}T{hour:02}{minute:02}{second:02}Z")
}

/// The order curl 8.5 gets wrong, and two known times.
#[test]
fn a_name_is_signed_before_a_longer_one_that_begins_with_it() {
    let server = Server {
        url: String::new(),
        region: "garage".to_owned(),
        key: "key".to_owned(),
        secret: "secret".to_owned(),
        bucket: String::new(),
    };
    let given = [
        ("x-amz-copy-source-if-match".to_owned(), "\"1\"".to_owned()),
        ("x-amz-copy-source".to_owned(), "/bucket/a".to_owned()),
    ];
    let time = stamp(1_369_353_600);
    assert_eq!(time, "20130524T000000Z");
    let added = signed(
        &server,
        ("PUT", "localhost", "/bucket/b"),
        &given,
        b"",
        &time,
    );
    let (_, line) = added.last().expect("the signature");
    assert!(
        line.contains(
            "SignedHeaders=host;x-amz-content-sha256;x-amz-copy-source;\
             x-amz-copy-source-if-match;x-amz-date,"
        ),
        "{line}"
    );
    assert_eq!(stamp(1_709_210_096), "20240229T123456Z");
}
