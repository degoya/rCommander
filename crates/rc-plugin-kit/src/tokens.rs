//! The tokens of the lines asked for, for a viewer whose lexer takes a line at a time and remembers
//! which strings were left open.
//!
//! The reader starts at the nearest checkpoint, and the lexer in the state the checkpoint kept, so
//! what a line starts inside of is known. Every line is decoded into the text `text` writes and
//! lexed on it, so every offset is a UTF-8 byte of that text's line. A string the file leaves open,
//! or a line ends unclosed, has its opening marked `invalid`.

use rc_plugin_text::{Decoder, Encoding};

use crate::lines::LineIndex;
use crate::reader::Reader;
use crate::types::{Failure, Source, Token, TokenClass};

/// The most tokens one line gets (the host's rule, `docs/plugins.md` "Validation of plugin
/// output"); the rest of the line stays uncoloured.
pub const MAX_TOKENS_PER_LINE: usize = 4096;
/// The bytes of a line that are lexed; the rest of a longer line stays uncoloured, and the next
/// line starts in the state the lexed part left. Even, so a UTF-16 unit is never cut.
pub const MAX_LINE_BYTES: usize = 1 << 20;
/// The window [`line_tokens`] reads through.
const LINE_CHUNK: u32 = 64 * 1024;

/// Where a string was opened that the file leaves open, or that its line ended without closing:
/// its opening, `width` bytes from byte `col` of `line`, shows as `invalid`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuoteOpen {
    pub line: u64,
    pub col: u32,
    pub width: u8,
}

/// The text of one line, `bytes` without its line break. `capped`: the line goes on past
/// `bytes`, so a character cut at the end is left out rather than replaced, and the text is the
/// start of the line's whole text. A line break is a whole unit in every encoding, so the text
/// is the same as that line of the whole file's.
pub fn decode_line(bytes: &[u8], capped: bool, encoding: Encoding, out: &mut String) {
    let mut decoder = Decoder::new(encoding);
    decoder.push(bytes, out);
    if !capped {
        decoder.finish(out);
    }
}

/// The tokens of lines `first..first + wanted`, one list per line. `lex` lexes a line from the
/// state it starts in and returns the next line's; it adds the line's tokens to the list it is
/// given, none for a line before `first`. `unclosed` is in the order of the file.
pub fn line_tokens<S: Source, L: Copy + Default>(
    src: &mut S,
    lines: &LineIndex<L>,
    encoding: Encoding,
    unclosed: &[QuoteOpen],
    first: u64,
    wanted: u64,
    mut lex: impl FnMut(&[u8], L, Option<&mut Vec<Token>>) -> L,
) -> Result<Vec<Vec<Token>>, Failure> {
    let point = lines.at_or_before(first);
    let mut reader = Reader::new(src, point.offset, LINE_CHUNK, encoding);
    let mut state = point.state;
    let mut bytes = Vec::new();
    let mut text = String::new();
    let mut out = Vec::new();
    let mut line = point.line;
    while line < first + wanted {
        let Some(capped) = reader.read_line(MAX_LINE_BYTES, &mut bytes)? else {
            break;
        };
        text.clear();
        decode_line(&bytes, capped, encoding, &mut text);
        if line >= first {
            let mut tokens: Vec<Token> = Vec::new();
            state = lex(text.as_bytes(), state, Some(&mut tokens));
            mark_unclosed(&mut tokens, line, unclosed);
            out.push(tokens);
        } else {
            state = lex(text.as_bytes(), state, None);
        }
        line += 1;
    }
    Ok(out)
}

/// The opening of a string `unclosed` (in the order of the file) names on `line` splits off its
/// token as `invalid`.
fn mark_unclosed(tokens: &mut Vec<Token>, line: u64, unclosed: &[QuoteOpen]) {
    let from = unclosed.partition_point(|open| open.line < line);
    for open in unclosed[from..].iter().take_while(|open| open.line == line) {
        let Some(index) = tokens.iter().position(|token| token.start == open.col) else {
            continue;
        };
        let token = tokens[index];
        let width = u32::from(open.width).min(token.len);
        tokens[index] = Token {
            start: token.start,
            len: width,
            class: TokenClass::Invalid,
        };
        if token.len > width {
            tokens.insert(
                index + 1,
                Token {
                    start: token.start + width,
                    len: token.len - width,
                    class: token.class,
                },
            );
        }
    }
    tokens.truncate(MAX_TOKENS_PER_LINE);
}

#[cfg(test)]
#[path = "tokens_tests.rs"]
mod tests;
