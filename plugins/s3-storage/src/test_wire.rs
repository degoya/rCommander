//! What goes over the wire of `test_support.rs`: S3's XML, ranges and escapes, written without
//! the code under test.

use crate::types::HttpResponse;

pub(crate) fn element(name: &str, body: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<{name} xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">{body}</{name}>"
    )
}

pub(crate) fn error_body(code: &str) -> String {
    format!("<Error><Code>{code}</Code><Message>secret detail</Message></Error>")
}

pub(crate) fn error(status: u16, code: &str) -> HttpResponse {
    answer(status, &error_body(code))
}

pub(crate) fn answer(status: u16, body: &str) -> HttpResponse {
    HttpResponse {
        status,
        headers: Vec::new(),
        body: body.as_bytes().to_vec(),
    }
}

/// `bytes=first-last`.
pub(crate) fn bounds(range: &str) -> (u64, u64) {
    let (first, last) = range
        .strip_prefix("bytes=")
        .and_then(|range| range.split_once('-'))
        .expect("a range");
    (first.parse().expect("first"), last.parse().expect("last"))
}

pub(crate) fn cut(data: &[u8], first: u64, last: u64) -> Vec<u8> {
    let skipped = data.iter().skip(usize::try_from(first).expect("first"));
    let count = usize::try_from(last - first + 1).expect("count");
    skipped.take(count).copied().collect()
}

/// `%XX` only, as an address is read; `+` stays.
pub(crate) fn unescape(text: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = text.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        if byte == b'%' {
            let digits = std::str::from_utf8(&after[..2]).expect("two digits");
            bytes.push(u8::from_str_radix(digits, 16).expect("hexadecimal"));
            rest = &after[2..];
        } else {
            bytes.push(byte);
            rest = after;
        }
    }
    String::from_utf8(bytes).expect("UTF-8")
}

/// As S3 writes a key with `encoding-type=url`.
pub(crate) fn escape(key: &str) -> String {
    key.bytes()
        .map(|byte| match byte {
            b' ' => "+".to_owned(),
            b'/' | b'.' | b'-' | b'_' => char::from(byte).to_string(),
            byte if byte.is_ascii_alphanumeric() => char::from(byte).to_string(),
            byte => format!("%{byte:02X}"),
        })
        .collect()
}
