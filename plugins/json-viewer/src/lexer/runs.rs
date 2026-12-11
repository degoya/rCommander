//! Runs of plain bytes taken at once (RC-120-47): the inside of a string and the blanks between
//! lexemes, which `open` would otherwise read a `peek` at a time over the whole file. Each takes
//! exactly what the loop a byte at a time takes - the same bytes, columns and captured bytes -
//! from the window already in memory; the byte that ends the run, or the first byte of the next
//! window, goes the usual way.

use super::Lexer;
use crate::reader::Bytes;

impl<B: Bytes> Lexer<B> {
    /// Inside a string in `quote`s: takes the bytes up to the next one the string loop must look
    /// at - the quote, a backslash, a line break, or a control character the dialect refuses.
    pub(super) fn take_string_run(&mut self, quote: u8) {
        let json5 = self.dialect.json5();
        let window = self.bytes.window();
        let run = window
            .iter()
            .position(|&byte| {
                byte == quote
                    || byte == b'\\'
                    || byte == b'\n'
                    || byte == b'\r'
                    || (byte < 0x20 && !json5)
            })
            .unwrap_or(window.len());
        let taken = window.get(..run).unwrap_or_default();
        if taken.is_empty() {
            return;
        }
        // A column is a character: every byte but a UTF-8 continuation byte starts one.
        self.column += taken.iter().filter(|byte| **byte & 0xC0 != 0x80).count() as u64;
        let room = self.capture_cap.saturating_sub(self.captured.len());
        self.captured
            .extend_from_slice(taken.get(..room.min(run)).unwrap_or_default());
        self.bytes.advance(run);
    }

    /// Between lexemes: skips the blanks but a line break, which `skip_whitespace` counts.
    pub(super) fn skip_blank_run(&mut self) {
        let json5 = self.dialect.json5();
        let window = self.bytes.window();
        let run = window
            .iter()
            .position(|&byte| {
                !(matches!(byte, b' ' | b'\t' | b'\r') || (json5 && matches!(byte, 0x0B | 0x0C)))
            })
            .unwrap_or(window.len());
        // Blanks are ASCII: a column each.
        self.column += run as u64;
        self.bytes.advance(run);
    }
}
