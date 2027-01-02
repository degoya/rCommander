//! The looks of the lists: the panels' files, the jobs of the queue window, the hits of find files,
//! the entries of the hotlist dialog and the connection tree.

use iced::{Color, Theme, widget::scrollable};
use rcubes::look::{
    self, Bar, BarStatus, Drag, DragStyle, Focus, HeadStyle, Line, RowStatus, RowStyle,
};

use crate::theme::{self, ROW_HEIGHT, Tokens, fonts::AreaFont};

/// The space between two jobs, and a job's row of one line with it.
const JOB_SPACING: f32 = 2.0;
pub const JOB_ROW: f32 = ROW_HEIGHT + JOB_SPACING;
/// The room at the left and right of a row's content.
const SIDES: f32 = 6.0;
/// iced's scroll bar is 10 wide, lies over the rows and takes no room of theirs.
const OVER_THE_ROWS: f32 = -10.0;

/// The room above and below a panel's rows and at their sides.
pub const FILES_PADDING: (f32, f32) = (2.0, 4.0);
/// The room at the left and right of a file's cells.
pub const FILES_SIDES: f32 = SIDES;
/// The scroll bar of a panel (RC-010-23) with the room round its thumb, beside the rows.
const FILES_BAR: Bar = Bar {
    width: 4.0,
    left: 1.0,
    right: 1.0,
    ends: 4.0,
    least: 16.0,
    jumps: false,
};
/// All the width a panel's list keeps from its rows.
pub const FILES_CHROME: f32 =
    2.0 * FILES_PADDING.1 + FILES_BAR.left + FILES_BAR.width + FILES_BAR.right;
/// The space above and below a title of a panel's head, and round its ground.
const TITLE_PAD: f32 = 3.0;
const TITLE_INSET: f32 = 2.0;

/// The files of a panel in rows `height` high (its tiles have a height of their own), `sides` from
/// a row's edges to its cells. [`file`] styles each row.
pub fn files(tokens: &'static Tokens, height: f32, sides: f32) -> look::List {
    look::List::new(|_: &Theme, _| RowStyle::default())
        .row(height, sides)
        .padding(FILES_PADDING.0, FILES_PADDING.1)
        .bar(FILES_BAR, move |_, status| {
            let held = status == BarStatus::Dragged;
            let over = status == BarStatus::Hovered;
            look::thumb(theme::thumb_fill(tokens, over, held), 2.0)
        })
        .opens_held()
        .focus(Focus::Program)
}

/// The head over a panel's files, `gap` between two titles, in the list's `font`. The keys of the
/// panel are the program's, and the title says itself which way the files are sorted.
pub fn files_head(tokens: &'static Tokens, font: AreaFont, gap: f32) -> look::Head {
    let style = move |_: &Theme| HeadStyle {
        ground: None,
        line: tokens.stroke,
        grip: Color::TRANSPARENT,
        place: tokens.accent,
    };
    // A title's line, iced's default 1.3 of the size, with the space around it.
    let title = font.size * 1.3 + 2.0 * TITLE_PAD;
    look::Head::new(style, move |_, status| theme::header_cell(tokens, status))
        .height(title + 2.0 * TITLE_INSET)
        .inset(TITLE_INSET)
        .gap(gap, 0.0)
        .text(font.size)
        .font(font.font)
        .no_arrow()
        .keyless()
        .tip(super::tip(tokens, std::time::Duration::ZERO))
}

/// A row in the tables' look, `cursor` and `marked` told apart.
pub fn row(tokens: &Tokens, cursor: bool, marked: bool, alternate: bool) -> RowStyle {
    file(tokens, (cursor, true), marked, alternate)
}

/// [`row`] of a panel, `(cursor, active)`: the panel without the keyboard has a quieter cursor.
pub fn file(
    tokens: &Tokens,
    (cursor, active): (bool, bool),
    marked: bool,
    alternate: bool,
) -> RowStyle {
    let style = theme::striped_row(tokens, cursor, active, marked, alternate);
    RowStyle {
        ground: style.background,
        text: style.text_color,
        border: style.border,
        pill: None,
    }
}

/// The jobs of the queue window, each in the style [`row`] gives it: 2 apart, scrolled as iced's
/// scrollable is.
pub fn jobs() -> look::List {
    let space = Line {
        above: 0.0,
        height: JOB_SPACING,
        below: 0.0,
    };
    look::List::new(|_: &Theme, _| RowStyle::default())
        .row(JOB_ROW, SIDES)
        .line(space, |_| Color::TRANSPARENT)
        // The space is between the rows, not after the last one.
        .around(0.0, -JOB_SPACING)
        .scrollable(OVER_THE_ROWS, scrollable::default)
        .focus(Focus::Program)
}

/// The entries of the hotlist dialog, 4 from its edges and scrolled as iced's scrollable is; what
/// is in a row keeps its own distance and takes the pointer's shape over all of it.
pub fn hotlist(tokens: &'static Tokens) -> look::List {
    look::List::new(move |_: &Theme, status| row(tokens, status.cursor, false, false))
        .row(ROW_HEIGHT, 0.0)
        .padding(0.0, 4.0)
        .around(4.0, 4.0)
        .scrollable(OVER_THE_ROWS, scrollable::default)
        .focus(Focus::Program)
}

/// The space between two rows of the connection tree, and a row with it.
const TREE_SPACING: f32 = 1.0;
pub const TREE_ROW: f32 = ROW_HEIGHT + TREE_SPACING;
/// The room below the last row, where a dragged node goes to the end of the root.
const TREE_END: f32 = 3.0 * ROW_HEIGHT;
/// What a level is moved in, the room of a row's sign and the space round it.
const TREE_INDENT: f32 = 16.0;
const TREE_SIGN: f32 = 16.0;
pub const TREE_GAP: f32 = 4.0;

/// The rows of the connection tree, 1 apart and scrolled as iced's scrollable is; the view styles
/// each ([`file`]). A drag shows a line where the node would go, or the folder it would go into as
/// the cursor's row: the thirds of a folder's row are before it, into it and behind it.
pub fn tree(tokens: &'static Tokens) -> look::List {
    let space = Line {
        above: 0.0,
        height: TREE_SPACING,
        below: 0.0,
    };
    let drag = Drag::new(move |_| DragStyle {
        cover: Color::TRANSPARENT,
        line: tokens.accent,
        words: iced::widget::container::Style::default(),
    });
    look::List::new(|_: &Theme, _| RowStyle::default())
        .row(TREE_ROW, SIDES)
        .line(space, |_| Color::TRANSPARENT)
        .around(0.0, TREE_END)
        .scrollable(OVER_THE_ROWS, scrollable::default)
        .drag(drag.line(2.0, 0.0).into_row(1.0 / 3.0).no_edge().no_words())
        .focus(Focus::Program)
}

/// Where the signs and the names of the connection tree stand.
pub fn tree_shape() -> look::Tree {
    look::Tree::new(TREE_INDENT, TREE_SIGN).gaps(TREE_GAP, TREE_GAP)
}

/// The field for a name in a row of the connection tree, as high as the row.
pub fn row_field() -> look::Field {
    super::field().padding([3, 8])
}

/// The hits of find files: whole rows without a scroll bar, three with a notch of the wheel.
pub fn hits(tokens: &'static Tokens) -> look::List {
    let none = Bar {
        width: 0.0,
        left: 0.0,
        right: 0.0,
        ..Bar::default()
    };
    look::List::new(move |_: &Theme, status| hit(tokens, status))
        .row(ROW_HEIGHT, SIDES)
        .bar(none, |_, _| look::thumb(Color::TRANSPARENT, 0.0))
        .whole_rows()
        .focus(Focus::Program)
}

/// The cursor's hit, or every second one while the stripes are on; none is marked.
fn hit(tokens: &Tokens, status: RowStatus) -> RowStyle {
    let alternate = theme::alternate(usize::from(status.odd));
    row(tokens, status.cursor, false, alternate)
}

#[cfg(test)]
#[path = "lists_tests.rs"]
mod tests;
