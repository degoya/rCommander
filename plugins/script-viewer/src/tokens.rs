//! The tokens of the lines asked for, for the `highlighted` output: `rc-plugin-kit`'s
//! ([`rc_plugin_kit::tokens`]), with this viewer's lexer.

use rc_plugin_kit::tokens;
use rc_plugin_text::Encoding;

use crate::lang::Lang;
use crate::lexer::{QuoteOpen, lex_line};
use crate::lines::LineIndex;
use crate::types::{Failure, Source, Token};

pub(crate) use rc_plugin_kit::tokens::decode_line;
pub use rc_plugin_kit::tokens::{MAX_LINE_BYTES, MAX_TOKENS_PER_LINE};

/// The tokens of lines `first..first + wanted`, one list per line.
pub(crate) fn line_tokens<S: Source>(
    src: &mut S,
    lines: &LineIndex,
    lang: Lang,
    encoding: Encoding,
    unclosed: &[QuoteOpen],
    first: u64,
    wanted: u64,
) -> Result<Vec<Vec<Token>>, Failure> {
    tokens::line_tokens(
        src,
        lines,
        encoding,
        unclosed,
        first,
        wanted,
        |line, state, tokens| match tokens {
            Some(tokens) => lex_line(lang, line, state, tokens),
            None => lex_line(lang, line, state, &mut ()),
        },
    )
}
