//! Sources and sinks for the tests: a file in memory or generated on the fly, counting what is
//! read from it; the tokens of a text as the classes and text they cover.
//!
//! The source, the sink and the generated content are `rc-plugin-kit`'s (RC-120-29),
//! re-exported here; the helpers below are this viewer's own.

use crate::Viewer;
use crate::types::TokenClass;

pub(crate) use rc_plugin_kit::test_support::*;

/// The tokens of every line of `text` as (class, the text they cover), read from the text the
/// viewer writes, so offsets after a U+FFFD count right.
pub(crate) fn highlighted(text: &[u8]) -> Vec<Vec<(TokenClass, String)>> {
    let (mut viewer, _) = Viewer::open(TestSource::new(text.to_vec())).expect("the document opens");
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

/// The tokens of the one line `text` is.
pub(crate) fn line(text: &str) -> Vec<(TokenClass, String)> {
    highlighted(text.as_bytes())
        .into_iter()
        .next()
        .unwrap_or_default()
}
