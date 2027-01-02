use iced::Background;
use rcubes::look::TabStatus;

use super::page_tab;
use crate::theme::tokens;

/// The chosen tab is in the text colour with the accent under it and no fill under the
/// pointer; the others are secondary and fill on hover.
#[test]
fn the_chosen_tab_is_marked_by_colour_and_bar() {
    let status = |chosen, hovered| TabStatus {
        chosen,
        hovered,
        ..TabStatus::default()
    };
    for dark in [false, true] {
        let tokens = tokens(dark);
        let chosen = page_tab(tokens, status(true, true));
        assert_eq!(chosen.text, tokens.text);
        assert_eq!(chosen.ground, None);
        assert_eq!(chosen.mark, Some(tokens.accent));
        let other = page_tab(tokens, status(false, false));
        assert_eq!(other.text, tokens.text_secondary);
        assert_eq!(other.ground, None);
        assert_eq!(other.mark, None);
        let hovered = page_tab(tokens, status(false, true));
        assert_eq!(
            hovered.ground,
            Some(Background::Color(tokens.cursor_fill_inactive))
        );
    }
}
