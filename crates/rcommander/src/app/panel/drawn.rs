//! The cursor as rCubes' list takes it, by its row.

use rcubes::list::Chosen;

use super::Pane;
use crate::app::App;

impl App {
    /// The lists of both panels and the connection tree know their cursors, after every message
    /// (`App::update`).
    pub(in crate::app) fn draw_cursors(&mut self) {
        self.panes.iter_mut().for_each(Pane::draw_cursor);
        if let Some(manager) = &mut self.connections {
            manager.tree.draw_cursor();
        }
    }
}

impl Pane {
    /// The list is to know the cursor where it stands now.
    pub fn draw_cursor(&mut self) {
        let row = self.cursor_row();
        if self.drawn.cursor() != Some(&row) {
            self.drawn = Chosen::one(row);
        }
    }

    /// The cursor's row for the list; the marks are the engine's selection ([`Pane::is_selected`]).
    pub fn drawn(&self) -> &Chosen<usize> {
        &self.drawn
    }
}
