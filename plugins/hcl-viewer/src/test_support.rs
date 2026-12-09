//! Sources and sinks for the tests: a file in memory or generated on the fly, counting what is
//! read from it; and a file's lines lexed, each token as its text.
//!
//! The source, the sink and the generated content are `rc-plugin-kit`'s (RC-120-29),
//! re-exported here; the helpers below are this viewer's own.

use crate::lexer::{LineState, lex_line};
use crate::types::{Token, TokenClass};

pub(crate) use rc_plugin_kit::test_support::*;

/// Every line of `text` lexed from the file's start, each token as its text and class.
pub(crate) fn lexed(text: &str) -> Vec<Vec<(&str, TokenClass)>> {
    let mut state = LineState::default();
    text.split('\n')
        .map(|line| {
            let line = line.strip_suffix('\r').unwrap_or(line);
            let mut tokens: Vec<Token> = Vec::new();
            state = lex_line(line.as_bytes(), state, &mut tokens);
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

/// The texts of the tokens of `class` in `lines`, in order.
pub(crate) fn texts_of<'a>(
    lines: &[Vec<(&'a str, TokenClass)>],
    class: TokenClass,
) -> Vec<&'a str> {
    lines
        .iter()
        .flatten()
        .filter(|(_, of)| *of == class)
        .map(|(text, _)| *text)
        .collect()
}

/// The class of the first token whose text is `text`, if one is.
pub(crate) fn class_of(lines: &[Vec<(&str, TokenClass)>], text: &str) -> Option<TokenClass> {
    lines
        .iter()
        .flatten()
        .find(|(of, _)| *of == text)
        .map(|(_, class)| *class)
}
