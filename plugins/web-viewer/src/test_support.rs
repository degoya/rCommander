//! Sources and sinks for the tests: a named file in memory or generated on the fly, counting
//! what is read from it; the tokens of a text as the classes and text they cover.
//!
//! The source, the sink and the generated content are `rc-plugin-kit`'s (RC-120-29),
//! re-exported here; the helpers below are this viewer's own.

use crate::Viewer;
use crate::types::TokenClass;

pub(crate) use rc_plugin_kit::test_support::*;

/// A source over `bytes`, the file named `name`.
pub(crate) fn named(bytes: &[u8], name: &str) -> TestSource<Vec<u8>> {
    let mut src = TestSource::new(bytes.to_vec());
    src.name = name.to_owned();
    src
}

/// The tokens of every line of `text`, the file named `name`, as (class, the text they cover),
/// read from the text the viewer writes, so offsets after a U+FFFD count right.
pub(crate) fn highlighted(name: &str, text: &[u8]) -> Vec<Vec<(TokenClass, String)>> {
    let (mut viewer, _) = Viewer::open(named(text, name)).expect("the document opens");
    let mut sink = VecSink::default();
    viewer.text(&mut sink).expect("text");
    let written = String::from_utf8(sink.0).expect("the text is UTF-8");
    let count = u32::try_from(viewer.line_count()).expect("a test has few lines");
    let tokens = viewer.tokens(0, count).expect("tokens");
    written
        .split('\n')
        .zip(tokens)
        .map(|(line, spans)| {
            spans
                .iter()
                .map(|span| {
                    let start = span.start as usize;
                    let text = line
                        .get(start..start + span.len as usize)
                        .expect("a span on character boundaries inside its line");
                    (span.class, text.to_owned())
                })
                .collect()
        })
        .collect()
}

/// The tokens of the one line `text` is, in the file named `name`.
pub(crate) fn line(name: &str, text: &str) -> Vec<(TokenClass, String)> {
    highlighted(name, text.as_bytes())
        .into_iter()
        .next()
        .unwrap_or_default()
}

/// The tokens of every line of `text`, all in one list.
pub(crate) fn all(name: &str, text: &str) -> Vec<(TokenClass, String)> {
    highlighted(name, text.as_bytes())
        .into_iter()
        .flatten()
        .collect()
}

/// The class of the first token covering exactly `needle` among `tokens`.
pub(crate) fn class_of(tokens: &[(TokenClass, String)], needle: &str) -> Option<TokenClass> {
    tokens
        .iter()
        .find(|(_, text)| text == needle)
        .map(|(class, _)| *class)
}

/// Asserts that each of `expected` is a token of `tokens`: its text, and its class.
#[track_caller]
pub(crate) fn assert_tokens(tokens: &[(TokenClass, String)], expected: &[(TokenClass, &str)]) {
    for (class, needle) in expected {
        assert_eq!(
            class_of(tokens, needle),
            Some(*class),
            "{needle:?} in {tokens:?}"
        );
    }
}

/// Asserts that no token covers exactly `needle`.
#[track_caller]
pub(crate) fn assert_plain(tokens: &[(TokenClass, String)], needle: &str) {
    assert_eq!(class_of(tokens, needle), None, "{needle:?} in {tokens:?}");
}
