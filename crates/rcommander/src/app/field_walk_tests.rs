use iced::{
    Rectangle,
    advanced::widget::{Id, Operation},
};

use super::{next, probe::Screen, tab};
use crate::{
    app::{Message, harness::chord},
    theme::layout,
};

#[test]
fn tab_goes_forward_shift_tab_back_and_nothing_else_walks() {
    assert_eq!(tab(&chord("Tab")), Some(false));
    assert_eq!(tab(&chord("Shift+Tab")), Some(true));
    assert_eq!(
        tab(&chord("Ctrl+Tab")),
        None,
        "Ctrl+Tab is the panels' tab key"
    );
    assert_eq!(tab(&chord("Enter")), None);
}

#[test]
fn the_walk_goes_round_the_fields() {
    assert_eq!(next(2, Some(0), false), Some(1), "password to its repeat");
    assert_eq!(next(2, Some(1), false), Some(0), "round to the first");
    assert_eq!(
        next(2, Some(0), true),
        Some(1),
        "Shift+Tab round to the last"
    );
    assert_eq!(next(3, Some(2), true), Some(1));
    assert_eq!(next(3, None, false), Some(0), "nothing focused: the first");
    assert_eq!(next(3, None, true), Some(2), "or the last");
    assert_eq!(next(0, None, false), None, "a card without fields");
}

/// The mark of the key is never drawn: the words of a checkbox are its label without it.
#[tokio::test]
async fn a_checkbox_draws_its_label_without_the_mark() {
    struct Texts(Vec<String>);
    impl Operation for Texts {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }

        fn text(&mut self, _id: Option<&Id>, _bounds: Rectangle, text: &str) {
            self.0.push(text.to_owned());
        }
    }
    let hidden = layout::check("&Hidden", false, true, |_| Message::Saved);
    let mut texts = Texts(Vec::new());
    Screen::new(hidden).await.run(&mut texts);
    assert_eq!(texts.0, ["Hidden"]);
}
