use super::*;
use crate::test_support::source;

const TEXT: &str = "one\r\n\"two\nthree\n";

/// One `string` token over each line; the state counts the lines lexed.
fn whole_lines(line: &[u8], state: u32, tokens: Option<&mut Vec<Token>>) -> u32 {
    if let Some(tokens) = tokens {
        tokens.push(Token {
            start: 0,
            len: u32::try_from(line.len()).expect("a short line"),
            class: TokenClass::String,
        });
    }
    state + 1
}

fn token(start: u32, len: u32, class: TokenClass) -> Token {
    Token { start, len, class }
}

#[test]
fn the_lines_asked_for_get_their_tokens_and_the_ones_before_only_the_state() {
    let mut states = Vec::new();
    let tokens = line_tokens(
        &mut source(TEXT),
        &LineIndex::new(0),
        Encoding::Utf8,
        &[],
        1,
        9,
        |line, state, tokens| {
            states.push((state, tokens.is_some()));
            whole_lines(line, state, tokens)
        },
    )
    .expect("tokens");
    assert_eq!(states, vec![(0, false), (1, true), (2, true)]);
    assert_eq!(
        tokens,
        vec![
            vec![token(0, 4, TokenClass::String)],
            vec![token(0, 5, TokenClass::String)],
        ]
    );
}

#[test]
fn the_opening_of_a_string_left_open_splits_off_as_invalid() {
    let open = |line, col, width| QuoteOpen { line, col, width };
    let tokens = line_tokens(
        &mut source(TEXT),
        &LineIndex::new(0),
        Encoding::Utf8,
        // On line 2 no token starts at the opening, so nothing changes there.
        &[open(0, 0, 9), open(1, 0, 1), open(2, 3, 1)],
        0,
        3,
        whole_lines,
    )
    .expect("tokens");
    assert_eq!(
        tokens,
        vec![
            // An opening wider than its token takes the token, no more.
            vec![token(0, 3, TokenClass::Invalid)],
            vec![
                token(0, 1, TokenClass::Invalid),
                token(1, 3, TokenClass::String)
            ],
            vec![token(0, 5, TokenClass::String)],
        ]
    );
}

#[test]
fn a_character_cut_at_the_cap_is_left_out() {
    let bytes = b"a\xE2\x82";
    let (mut capped, mut whole) = (String::new(), String::new());
    decode_line(bytes, true, Encoding::Utf8, &mut capped);
    decode_line(bytes, false, Encoding::Utf8, &mut whole);
    assert_eq!(capped, "a");
    assert_eq!(whole, "a\u{FFFD}");
}
