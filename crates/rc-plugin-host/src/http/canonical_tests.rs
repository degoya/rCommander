use url::Url;

use super::target;
use crate::failure::codes;

fn base() -> Url {
    Url::parse("https://s3.example.net:9000/").expect("an address")
}

/// The path and query `raw` is signed and sent as.
fn built(raw: &str) -> String {
    let url = target(&base(), raw).unwrap_or_else(|failure| panic!("{raw}: {failure:?}"));
    let query = url.query().map(|query| format!("?{query}"));
    format!("{}{}", url.path(), query.unwrap_or_default())
}

#[test]
fn a_path_is_encoded_exactly_once() {
    for (raw, sent) in [
        ("/bucket/a b.txt", "/bucket/a%20b.txt"),
        ("/bucket/a%20b.txt", "/bucket/a%20b.txt"),
        ("/bucket/a+b", "/bucket/a%2Bb"),
        ("/bucket/a%2bb", "/bucket/a%2Bb"),
        ("/bucket/100%25", "/bucket/100%25"),
        ("/bucket/a%2520b", "/bucket/a%2520b"),
        ("/bucket/\u{e4}\u{df}", "/bucket/%C3%A4%C3%9F"),
        ("/bucket/%c3%a4", "/bucket/%C3%A4"),
        ("/bucket/a//b", "/bucket/a//b"),
        ("/bucket//", "/bucket//"),
        ("/bucket/%7Etilde~", "/bucket/~tilde~"),
        ("/bucket/a%2Fb", "/bucket/a/b"),
        ("/bucket/a%5Cb", "/bucket/a%5Cb"),
        ("/bucket/a%23b%3Fc", "/bucket/a%23b%3Fc"),
        ("/bucket/a%0Ab", "/bucket/a%0Ab"),
        ("/bucket/...", "/bucket/..."),
        (
            "/bucket/!'()*:@&=;,$[]",
            "/bucket/%21%27%28%29%2A%3A%40%26%3D%3B%2C%24%5B%5D",
        ),
        ("https://s3.example.net:9000//bucket", "//bucket"),
        ("HTTPS://s3.example.net:9000/bucket", "/bucket"),
        ("https://s3.example.net:9000", "/"),
        ("bucket/key", "/bucket/key"),
    ] {
        assert_eq!(built(raw), sent, "{raw}");
    }
}

#[test]
fn a_query_is_encoded_once_and_sorted() {
    for (raw, sent) in [
        ("/b?uploads", "/b?uploads="),
        ("/b?", "/b"),
        ("/b?prefix=J&max-keys=2", "/b?max-keys=2&prefix=J"),
        ("/b?prefix=a/b c", "/b?prefix=a%2Fb%20c"),
        ("/b?prefix=a%2Fb%20c", "/b?prefix=a%2Fb%20c"),
        ("/b?token=a+b==", "/b?token=a%2Bb%3D%3D"),
        ("/b?a=2&a=1&&B=3", "/b?B=3&a=1&a=2"),
        ("/b?marker=x://y?z", "/b?marker=x%3A%2F%2Fy%3Fz"),
        ("?list-type=2", "/?list-type=2"),
        ("https://s3.example.net:9000?list-type=2", "/?list-type=2"),
    ] {
        assert_eq!(built(raw), sent, "{raw}");
    }
}

/// What an address parser would change or drop is refused, never signed as something else.
#[test]
fn an_address_that_would_change_is_refused() {
    for raw in [
        "/bucket/..",
        "/bucket/../other",
        "/bucket/./key",
        "/bucket/%2e%2E/other",
        "/bucket/.%2e",
        "/bucket/a%2F..%2Fb",
        "../other",
        "/bucket/a\\b",
        "/bucket/a\tb",
        "/bucket/a\nb",
        "/bucket/key#part",
        "/bucket/100%",
        "/bucket/%zz",
        "/bucket/%4",
        "/bucket?prefix=100%",
        "/bucket?X-Amz-Signature=00",
        "/bucket?x%2Damz-credential=key",
        "//s3.example.net:9000/bucket",
        "https:/s3.example.net:9000/bucket",
        "https:///s3.example.net:9000/bucket",
        " https://s3.example.net:9000/bucket",
    ] {
        let failure = target(&base(), raw).expect_err(raw);
        assert_eq!(failure.code(), Some(codes::PLUGIN_BAD_OUTPUT), "{raw}");
    }
    let long = format!("/bucket/{}", "a".repeat(20_000));
    assert_eq!(
        target(&base(), &long).expect_err("too long").code(),
        Some(codes::PLUGIN_REQUEST_TOO_LARGE)
    );
}

/// An entered address with a path of its own: a relative address continues in its folder.
#[test]
fn a_relative_address_continues_the_entered_one() {
    let base = Url::parse("https://nas.example.net/s3/").expect("an address");
    for (raw, sent) in [
        ("bucket/a b", "/s3/bucket/a%20b"),
        ("/bucket", "/bucket"),
        ("", "/s3/"),
        ("?location", "/s3/"),
    ] {
        assert_eq!(target(&base, raw).expect(raw).path(), sent, "{raw}");
    }
}
