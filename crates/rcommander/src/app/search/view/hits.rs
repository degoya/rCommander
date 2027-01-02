//! The find-files dialog's hits: path, size and date under their header.

use iced::{
    Alignment, Element, Length,
    alignment::Horizontal,
    widget::{Space, column, container, row, sensor},
};
use rc_engine::{VfsPath, archive_file};
use rcubes::list::{Event, Keys, List};

use super::wrap;
use crate::{
    app::{
        Message,
        search::{SearchDialog, SearchMsg, results::Row},
    },
    format,
    i18n::t,
    theme::{
        self, ROW_HEIGHT, Tokens,
        cubes::lists,
        fit::{self, line},
        focus,
    },
};

const SIZE_WIDTH: f32 = 96.0;
const DATE_WIDTH: f32 = 128.0;

/// The hits: path, size, date; a click puts the cursor on one, a double-click goes to it, the
/// wheel scrolls. Only the rows on screen are built.
pub(super) fn hit_list<'a>(
    dialog: &'a SearchDialog,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let results = &dialog.results;
    let header = row![
        line(t!("search.column_path"))
            .color(tokens.text_secondary)
            .width(Length::Fill),
        line(t!("column.size"))
            .color(tokens.text_secondary)
            .width(SIZE_WIDTH)
            .align_x(Horizontal::Right),
        line(t!("column.date"))
            .color(tokens.text_secondary)
            .width(DATE_WIDTH),
    ]
    .spacing(8)
    .padding([0, 6]);
    let cells = move |index: usize| -> Element<'a, Message> {
        match results.row(index) {
            Some(Row::Hit(hit)) => {
                let size = if hit.entry.is_dir_like() {
                    t!("panel.dir_marker").to_owned()
                } else {
                    format::size(hit.entry.size)
                };
                row![
                    fit::path_cell(shown(&hit.path), 1, false, tokens),
                    line(size).width(SIZE_WIDTH).align_x(Horizontal::Right),
                    line(format::date(hit.entry.modified)).width(DATE_WIDTH),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .into()
            }
            // The line before a duplicate group (RC-100-98), as Total Commander draws it.
            Some(Row::Group { size, count }) => line(group_line(size, count))
                .color(tokens.text_secondary)
                .into(),
            None => Space::new().into(),
        }
    };
    let name = move |index: usize| match results.row(index) {
        Some(Row::Hit(hit)) => shown(&hit.path),
        Some(Row::Group { size, count }) => group_line(size, count),
        None => String::new(),
    };
    let keys = Keys::new(results.row_count(), |index| index);
    // Each search is a new list, which begins at its top; only whole rows are drawn.
    let rows = List::new("search.hits", keys, results.chosen(), name, cells)
        .id(format!("search.hits.{}", dialog.generation))
        .single()
        .height(results.page() as f32 * ROW_HEIGHT)
        .look(lists::hits(tokens))
        .on_event(|event| match event {
            // The right button chooses a hit first, so this chooses it again.
            Event::Click { key, .. } | Event::Menu { key, .. } => wrap(SearchMsg::Click(key)),
            Event::Open(key) => wrap(SearchMsg::Open(key)),
            // The keys are the dialog's and nothing is dragged, so no other event comes. Every
            // button that goes down sends this one already.
            _ => Message::Press,
        });
    let list = container(rows).height(Length::Fill).width(Length::Fill);
    // The list reports its height, so as many hits are drawn as fit.
    let list = sensor(list)
        .on_show(|size| wrap(SearchMsg::Viewport(theme::rows_for(size.height))))
        .on_resize(|size| wrap(SearchMsg::Viewport(theme::rows_for(size.height))));
    // The hits are one stop of the ring; the dialog moves their cursor with the arrows.
    let list = focus::choice(list, "search.hits", None, None);
    column![header, list].spacing(4).height(Length::Fill).into()
}

/// What the line before a duplicate group says: how many files, and the size of each.
fn group_line(size: u64, count: usize) -> String {
    t!(
        "search.group_line",
        count = format::count(count as u64),
        size = format::size(size)
    )
}

/// A hit's path as the dialog shows it: inside an archive, the archive file's path, a `>` quote
/// mark and the path inside (`C:\data\a.zip > docs/readme.md` with U+203A, RC-100-93).
pub(super) fn shown(path: &VfsPath) -> String {
    match archive_file(path) {
        Some(file) => format!(
            "{} \u{203a} {}",
            file.path.display(),
            path.path
                .to_string_lossy()
                .trim_start_matches(['/', '\\'])
                .replace('\\', "/")
        ),
        None => path.path.display().to_string(),
    }
}
