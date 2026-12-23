use super::masked;

const KEY: &str = "AKIA/canary+5521=&<x>";

fn hidden(text: &str, value: &str) -> String {
    let bytes = masked(text.as_bytes(), &[value.as_bytes()])
        .unwrap_or_else(|| panic!("nothing masked in {text}"));
    String::from_utf8(bytes).expect("text")
}

#[test]
fn a_value_is_masked_however_the_server_wrote_it() {
    for written in [
        KEY,
        "AKIA%2Fcanary%2B5521%3D%26%3Cx%3E",
        "AKIA%2fcanary%2b5521%3d%26%3cx%3e",
        "AKIA%252Fcanary%252B5521%253D%2526%253Cx%253E",
        "%41%4B%49%41/canary+5521=&<x>",
        "AKIA/canary+5521=&amp;&lt;x&gt;",
        "AKIA&#47;canary&#x2B;5521&#x3d;&#38;&#x0003C;x&gt;",
        "AKIA\\/canary+5521=\\u0026\\u003cx\\u003E",
        "414B49412f63616e6172792b353532313D263c783e",
        "41 4B 49 41 2F 63 61 6E 61 72 79 2B 35 35 32 31 3D 26 3C 78 3E",
    ] {
        assert_eq!(
            hidden(&format!("<K>{written}</K> {written}"), KEY),
            "<K>[redacted]</K> [redacted]",
            "{written}"
        );
    }
}

/// A value holding an escape of its own is found plain and escaped.
#[test]
fn a_value_with_a_percent_sign_is_masked() {
    assert_eq!(hidden("a pass%25word b", "pass%25word"), "a [redacted] b");
    assert_eq!(hidden("a pass%2525word b", "pass%25word"), "a [redacted] b");
    assert_eq!(
        hidden("p\u{e4}ss: %C3%A4bcd", "\u{e4}bcd"),
        "p\u{e4}ss: [redacted]"
    );
}

#[test]
fn everything_else_stays_as_it_was() {
    let values: [&[u8]; 3] = [KEY.as_bytes(), b"ab", b""];
    for text in [
        "",
        "AKIA/canary",
        "ab abc %",
        "%2",
        "&#;&#x;&amp",
        "\\u00",
        "AKIA%2",
        "41 4B 49",
    ] {
        assert_eq!(masked(text.as_bytes(), &values), None, "{text}");
    }
    assert_eq!(masked(&[0xff, 0x00, b'%', b'A'], &values), None);
}

/// Where one value starts with another, the longer one goes.
#[test]
fn the_longest_value_is_masked() {
    let values: [&[u8]; 2] = [b"token", b"token-long"];
    assert_eq!(
        masked(b"x token-long y token", &values).expect("masked"),
        b"x [redacted] y [redacted]"
    );
}
