use iced::Background;
use rcubes::look::RowStatus;

use super::{hit, row};
use crate::theme::tokens;

/// The cursor, a marked row, both and neither, as the tables draw them: the fill is the cursor's
/// where both are, the text tells the mark.
#[test]
fn a_row_shows_the_cursor_and_the_mark_apart() {
    for dark in [false, true] {
        let tokens = tokens(dark);
        let fill = |cursor, marked, alternate| row(tokens, cursor, marked, alternate).ground;
        let color = |color| Some(Background::Color(color));
        assert_eq!(fill(true, false, true), color(tokens.cursor_fill));
        assert_eq!(fill(true, true, false), color(tokens.cursor_fill));
        assert_eq!(fill(false, true, true), color(tokens.selected_fill));
        assert_eq!(fill(false, false, true), color(tokens.stripe_fill));
        assert_eq!(fill(false, false, false), None);
        let text = |cursor, marked| row(tokens, cursor, marked, false).text;
        assert_eq!(text(true, true), Some(tokens.marked));
        assert_eq!(text(true, false), Some(tokens.cursor_text));
        assert_eq!(text(false, false), Some(tokens.list_text));
    }
}

/// The list counts the cursor's hit as chosen; it is drawn as the cursor and not as marked.
#[test]
fn the_cursor_of_the_hits_is_no_mark() {
    let tokens = tokens(false);
    let status = RowStatus {
        chosen: true,
        cursor: true,
        ..RowStatus::default()
    };
    let style = hit(tokens, status);
    assert_eq!(style.ground, Some(Background::Color(tokens.cursor_fill)));
    assert_eq!(style.text, Some(tokens.cursor_text));
    assert_eq!(hit(tokens, RowStatus::default()).ground, None);
}
