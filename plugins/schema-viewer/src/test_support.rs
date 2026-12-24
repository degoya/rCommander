//! Sources and sinks for the tests: a file in memory or generated on the fly, counting what is
//! read from it; and a file's lines lexed, each token as its text.
//!
//! The source, the sink and the generated content are `rc-plugin-kit`'s (RC-120-29),
//! re-exported here; the helpers below are this viewer's own.

use crate::lang::Lang;
use crate::lexer::{LineState, lex_line};
use crate::types::{Token, TokenClass};

pub(crate) use rc_plugin_kit::test_support::*;

/// A source over `text`, named `schema.proto`.
pub(crate) fn source(text: &str) -> TestSource<Vec<u8>> {
    named("schema.proto", text)
}

/// A source over `text`, named `name`.
pub(crate) fn named(name: &str, text: &str) -> TestSource<Vec<u8>> {
    TestSource::new(text.as_bytes().to_vec()).named(name)
}

/// Every line of `text` lexed as `lang` from the file's start, each token as its text and class.
pub(crate) fn lexed(lang: Lang, text: &str) -> Vec<Vec<(&str, TokenClass)>> {
    let mut state = LineState::default();
    text.split('\n')
        .map(|line| {
            let line = line.strip_suffix('\r').unwrap_or(line);
            let mut tokens: Vec<Token> = Vec::new();
            state = lex_line(lang, line.as_bytes(), state, &mut tokens);
            tokens
                .iter()
                .map(|token| {
                    let start = token.start as usize;
                    (&line[start..start + token.len as usize], token.class)
                })
                .collect()
        })
        .collect()
}
