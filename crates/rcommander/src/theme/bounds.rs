//! Where a container or a list is in the window (RC-120-30): the file list's context menu measures
//! the panel's rows, the drive menus the button they open from.

use iced::{
    Rectangle, Task, Vector,
    advanced::widget::{
        Id, Operation, operate,
        operation::{Outcome, Scrollable},
    },
};

/// The bounds of the container with `id` as laid out, or of the rows of the list with it, in window
/// coordinates; `None` when it is not shown.
pub fn of(id: Id) -> Task<Option<Rectangle>> {
    operate(find(id))
}

/// The operation of [`of`].
pub fn find(id: Id) -> impl Operation<Option<Rectangle>> {
    Bounds { id, found: None }
}

/// A widget operation that finds the bounds of the container or the list with `id`.
struct Bounds {
    id: Id,
    found: Option<Rectangle>,
}

impl Operation<Option<Rectangle>> for Bounds {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Option<Rectangle>>)) {
        operate(self);
    }

    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        if id == Some(&self.id) {
            self.found = Some(bounds);
        }
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        _content: Rectangle,
        _moved: Vector,
        _state: &mut dyn Scrollable,
    ) {
        self.container(id, bounds);
    }

    fn finish(&self) -> Outcome<Option<Rectangle>> {
        Outcome::Some(self.found)
    }
}
