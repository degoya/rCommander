//! No window draws the `&` that marks an access key (RC-130-109). [`Marks`] reads every text of what
//! the tests lay out ([`Screen`]), so each dialog a test opens is held to it;
//! the repo lint `access_keys` reads the sources of the others.

use iced::{
    Rectangle,
    advanced::widget::{Id, Operation},
};

use super::probe::Screen;
use crate::{i18n, theme::mnemonic::Label};

/// `screen`, every text of it read.
pub fn read(mut screen: Screen<'_>) -> Screen<'_> {
    screen.run(&mut Marks);
    screen
}

/// Fails on a text of the catalogue drawn with its mark. A name of the person's may have an `&`.
struct Marks;

impl Operation for Marks {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn text(&mut self, _id: Option<&Id>, _bounds: Rectangle, text: &str) {
        let marked = Label::parse(text).letter.is_some();
        assert!(
            !marked || !i18n::is_as_written(text),
            "\"{text}\" is drawn with the mark of its access key"
        );
    }
}
