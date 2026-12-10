//! Sources and sinks for the tests: a file in memory or generated on the fly, counting what is
//! read from it.
//!
//! The source, the sink and the generated content are `rc-plugin-kit`'s (RC-120-29),
//! re-exported here; the helpers below are this viewer's own.

use crate::lexer::{LineState, lex_line};
use crate::types::{Format, TokenClass};

pub(crate) use rc_plugin_kit::test_support::*;

/// A source over `bytes` named `name`.
pub(crate) fn named(bytes: &[u8], name: &str) -> TestSource<Vec<u8>> {
    let mut src = TestSource::new(bytes.to_vec());
    src.name = name.to_owned();
    src
}

/// The tokens of `line` lexed in `format` from `state`, as the text each covers, and the state
/// the next line starts in.
pub(crate) fn pieces(
    line: &str,
    state: LineState,
    format: Format,
) -> (Vec<(&str, TokenClass)>, LineState) {
    let mut tokens = Vec::new();
    let next = lex_line(line.as_bytes(), state, format, Some(&mut tokens));
    let pieces = tokens
        .iter()
        .map(|token| {
            let start = token.start as usize;
            (&line[start..start + token.len as usize], token.class)
        })
        .collect();
    (pieces, next)
}
