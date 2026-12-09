//! Where a container is in the window (RC-120-30): the file list's context menu measures the
//! panel's list, the drive menus the button they open from.

use iced::{
    Rectangle, Task,
    advanced::widget::{Id, Operation, operate, operation::Outcome},
};

/// The bounds of the container with `id` as laid out, in window coordinates; `None` when it is
/// not shown.
pub fn of(id: Id) -> Task<Option<Rectangle>> {
    operate(Bounds { id, found: None })
}

/// A widget operation that finds the bounds of the container with `id`.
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

    fn finish(&self) -> Outcome<Option<Rectangle>> {
        Outcome::Some(self.found)
    }
}
