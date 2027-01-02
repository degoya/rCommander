use iced::{
    Element,
    advanced::widget::{Tree, tree::Tag},
};

use super::strip;
use crate::theme::{
    focus::{Kind, State},
    tokens,
};

/// The kinds of the stops in `tree`.
fn survey(tree: &Tree, stops: &mut Vec<Kind>) {
    if tree.tag == Tag::of::<State>() {
        stops.push(tree.state.downcast_ref::<State>().kind());
    }
    for child in &tree.children {
        survey(child, stops);
    }
}

/// The row of tabs is one stop of the ring, a choice: Tab reaches it once and the arrows work
/// it; its tabs are no stops of their own.
#[test]
fn the_strip_is_one_choice_stop_of_the_ring() {
    let strip: Element<'_, u8> = strip(
        &[(1, "One"), (2, "Two"), (3, "Three")],
        2,
        "tabs",
        |tab| tab,
        tokens(false),
    );
    let mut stops = Vec::new();
    survey(&Tree::new(strip.as_widget()), &mut stops);
    assert_eq!(stops, vec![Kind::Choice]);
}
