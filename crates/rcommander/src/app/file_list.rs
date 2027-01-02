//! A panel's file list: the files in rCubes' table with its head that sorts (`header.rs`), as names
//! in columns in the brief view or as tiles in the thumbnails (`grid.rs`, RC-100-89), each with its
//! scroll bar (RC-010-23), and the status line with its sums and the hidden-files
//! switch. A panel on a server adds the rights column,
//! as `ls -l` prints them: always over SFTP, over FTP when the server lists them (RC-070-03). The
//! owner column follows where it is switched on and the backend names owners (RC-060-02). A column
//! set or the comments view (RC-100-90) shows its own columns instead (`shown.rs`), some of them
//! filled by content plugins (`plugin_cell.rs`, RC-120-42). While a long
//! listing still arrives, the status line counts what came so far. In a git repository, with
//! `panels.git_status` on, the rows carry their git marks and the status line the branch
//! (`git_marks.rs`, RC-100-97).
//!
//! Which row stands first is the pane's (`panel.rs`): the list draws from there on, scrolls by whole
//! rows and says where the wheel or the bar brought it (`Message::ScrollTo`). It builds only the rows
//! in sight, whatever the directory's length, and tells how much room they have
//! (`Message::Viewport`), from which `update` learns how many rows and brief columns fit and how wide
//! the name column is (`columns.rs`, with the widths the person dragged, RC-010-20). The cells are
//! drawn in `rows.rs`, in the list's chosen font (RC-010-17); a row's height is the font's plus
//! `appearance.row_spacing`.

use iced::{
    Alignment, Element, Length, Rectangle, Size,
    widget::{Space, column, container, mouse_area, row},
};
use rc_engine::{ColumnSetSpec, ListMode, PanelId};
use rc_vfs::{BackendId, Entry};
use rcubes::{
    brief::Brief,
    list::{Event, Keys, Room},
    look::RowStyle,
    table::Table,
};

use super::{
    App, Message,
    context_menu::{self, ContextMessage},
    drag::DragMsg,
    keys::{FoldersBox, FoldersMsg, PromptKind},
    panel::{BRIEF_COLUMN_WIDTH, Pane},
    resize::Resize,
};
use crate::{
    i18n::{counted::Counted, t},
    theme::{
        self, Tokens,
        cubes::lists::{self, FILES_CHROME, FILES_PADDING, FILES_SIDES},
        fit, fonts, layout,
    },
};

mod columns;
mod git_marks;
mod grid;
mod header;
mod not_connected;
mod plugin_cell;
mod rows;
mod shown;

use columns::{BRIEF_GAP, PILL_WIDTH, SPACING, brief_width, columns, split_room, split_shown};
pub(super) use columns::{Column, ColumnWidths};
use rows::{About, RowState, brief_cell, cell, name_cell, pill, value_cell};
use shown::Shown;

/// The kept masks shown below the mask prompt's field; ArrowUp reaches the others.
const RECENT_MASKS: usize = 4;

impl App {
    /// The files of `side` in the panel's view.
    pub(super) fn file_list(&self, side: PanelId, tokens: &'static Tokens) -> Element<'_, Message> {
        let pane = self.pane(side);
        if pane.state.unconnected {
            return not_connected::notice(side, tokens);
        }
        let files = if pane.thumbnails() {
            self.grid(side, tokens)
        } else if pane.brief() {
            self.brief(side, tokens)
        } else {
            self.table(side, tokens)
        };
        // What the list leaves: a right click beside the rows, and the wheel with Ctrl.
        mouse_area(files)
            .on_scroll(move |delta| Message::Scroll(side, delta))
            .on_right_press(Message::ContextMenu(ContextMessage::Beside(side)))
            .into()
    }

    /// The full view, a column set or the comments: the files in columns under their head.
    fn table(&self, side: PanelId, tokens: &'static Tokens) -> Element<'_, Message> {
        let pane = self.pane(side);
        let shown = shown_columns(pane, &self.resize);
        let (font, height) = (fonts::list(), fonts::list_row_height());
        let scale = font.column_scale();
        let heads = header::columns(pane, &shown, scale);
        let on_columns = header::on_columns(side, &shown, scale);
        let sizes = split_shown(pane.width(), &shown, scale);
        let room = shown.clone();
        let keys = Keys::new(pane.rows(), |row| row);
        let cell = move |row: usize, index: &usize| {
            self.file_cell(side, row, (*index, &shown), &sizes, tokens)
        };
        Table::new("panel.files", keys, pane.drawn(), heads, name(pane), cell)
            .id(context_menu::list_id(side))
            .look(lists::files(tokens, height, FILES_SIDES))
            .head(lists::files_head(tokens, font, SPACING))
            .widths(move |width| {
                split_room(width, &room, scale)
                    .into_iter()
                    .enumerate()
                    .collect()
            })
            .around((PILL_WIDTH + SPACING, 0.0), move |row, cells| {
                match self.rename_field(side, row, height) {
                    Some(field) => field,
                    None => row![pill(self.row_state(side, row), tokens), cells]
                        .spacing(SPACING)
                        .align_y(Alignment::Center)
                        .into(),
                }
            })
            .fixed_order()
            .tells_more()
            .on_columns(on_columns)
            .on_event(on_file(side, false))
            .top(pane.top(), move |row| Message::ScrollTo(side, row))
            .on_room(move |room| seen(side, room))
            .chosen_by(|row| pane.is_selected(row))
            .keeps_choice()
            .row_style(move |row, _, _| self.file_style(side, row, tokens))
            .into()
    }

    /// The brief view: names alone, down and on in the next column.
    fn brief(&self, side: PanelId, tokens: &'static Tokens) -> Element<'_, Message> {
        let pane = self.pane(side);
        let height = fonts::list_row_height();
        let keys = Keys::new(pane.rows(), |row| row);
        let cell = move |row: usize, _| match self.rename_field(side, row, height) {
            Some(field) => field,
            None => {
                let entry = pane.entry_index(row).map(|index| &pane.entries()[index]);
                let icon = self.icons.of(&pane.state.path, entry);
                let git = pane.state.git.as_deref();
                let mark = entry.and_then(|entry| git.and_then(|git| git.mark(&entry.name)));
                let room = brief_width(pane.width(), pane.columns(), icon.is_some());
                brief_cell(entry, icon, self.row_state(side, row), mark, room, tokens)
            }
        };
        // The pane counts the columns by the whole width (`Pane::set_width`), the list by what the
        // rows have of it.
        let least = if pane.width() > FILES_CHROME {
            (pane.width() - FILES_CHROME) / pane.columns() as f32 - 0.01
        } else {
            BRIEF_COLUMN_WIDTH
        };
        Brief::new("panel.files", keys, pane.drawn(), name(pane), cell)
            .id(context_menu::list_id(side))
            .columns(least, BRIEF_GAP)
            .look(lists::files(tokens, height, FILES_SIDES))
            .on_event(on_file(side, true))
            .top(pane.top(), move |row| Message::ScrollTo(side, row))
            .on_room(move |room| seen(side, room))
            .chosen_by(|row| pane.is_selected(row))
            .keeps_choice()
            .row_style(move |row, _, _| self.file_style(side, row, tokens))
            .into()
    }

    /// What `row` shows in the column `index` of `shown`, whose widths are `sizes`.
    fn file_cell<'a>(
        &'a self,
        side: PanelId,
        row: usize,
        (index, shown): (usize, &[Shown]),
        sizes: &[f32],
        tokens: &'static Tokens,
    ) -> Element<'a, Message> {
        let pane = self.pane(side);
        let state = self.row_state(side, row);
        let entry = pane.entry_index(row).map(|index| &pane.entries()[index]);
        let (column, width) = (shown[index].column, sizes[index]);
        let about = entry.map_or_else(About::default, |entry| About {
            archive: pane.state.archive.as_deref(),
            counted: pane.state.dir_sizes.get(&entry.name),
            comment: pane.state.comment(&entry.name),
            git: (pane.state.git.as_deref()).and_then(|git| git.mark(&entry.name)),
            plugins: plugin_cell::PluginCells {
                values: pane.state.columns.content.as_deref(),
                catalogue: self.resize.content.catalogue(),
            },
        });
        if column != Column::Name {
            return value_cell(entry, about, state, (column, width), tokens);
        }
        let icon = self.icons.of(&pane.state.path, entry);
        // The name without its extension where an extension column follows, else whole (a column
        // set without one, RC-100-90).
        let whole = shown.iter().all(|shown| shown.column != Column::Ext);
        name_cell(entry, icon, about, state, (whole, width), tokens)
    }

    /// How `row` of `side` is drawn now.
    fn row_state(&self, side: PanelId, row: usize) -> RowState {
        let pane = self.pane(side);
        let fonts = fonts::fonts();
        RowState {
            cursor: row == pane.cursor_row(),
            active: side == self.active,
            selected: pane.is_selected(row),
            font: fonts.list,
            names: fonts.names,
            at: (side, row),
        }
    }

    /// The colours of `row` for cursor, selection and stripe; the one being renamed has the cursor's.
    fn file_style(&self, side: PanelId, row: usize, tokens: &'static Tokens) -> RowStyle {
        if self.renames(side, row) {
            return lists::row(tokens, true, false, false);
        }
        let state = self.row_state(side, row);
        // By the row's place in the listing, so the stripe stays with its entry.
        let alternate = theme::alternate(row);
        lists::file(
            tokens,
            (state.cursor, state.active),
            state.selected,
            alternate,
        )
    }

    /// The panel's status line, or the mask prompt while Num+ or Num- asks for one.
    pub(super) fn status_line(
        &self,
        side: PanelId,
        tokens: &'static Tokens,
    ) -> Element<'_, Message> {
        let pane = self.pane(side);
        let line: Element<'_, Message> = match &self.prompt {
            Some(prompt) if prompt.panel == side && prompt.kind != PromptKind::Path => {
                let label = match prompt.kind {
                    PromptKind::Select => t!("prompt.select"),
                    PromptKind::Deselect => t!("prompt.deselect"),
                    // RC-100-92: the tab menu's "Rename tab".
                    PromptKind::TabTitle(_) | PromptKind::Path => t!("prompt.tab_title"),
                };
                let field = super::path_bar::prompt_field(label, &prompt.text);
                if prompt.kind.takes_masks() {
                    return self.mask_prompt(field, prompt.folders, tokens);
                }
                field
            }
            _ => status_text(pane, tokens),
        };
        column![divider(tokens), container(line).padding([4, 12])].into()
    }
}

/// What a click on a file does: it puts the cursor there, a double click opens it. In a cell that is
/// all name (the brief view, a tile) the press is one on the name, which may rename (RC-120-03).
fn on_file(side: PanelId, all_name: bool) -> impl Fn(Event<usize>) -> Message {
    move |event| match event {
        Event::Click { key, .. } if all_name => Message::Drag(DragMsg::NamePress(side, key)),
        Event::Click { key, .. } => Message::Click(side, key),
        Event::Open(key) => Message::Open(side, key),
        Event::Menu { key, .. } => Message::ContextMenu(ContextMessage::Row(side, key)),
        // The keys are the window's and the list moves nothing, so no other event comes. Every
        // button that goes down sends this one already.
        _ => Message::Press,
    }
}

/// The room of the rows as the pane counts it: the list's whole width, the height of its rows.
fn seen(side: PanelId, room: Room) -> Message {
    Message::Viewport(side, Size::new(room.width + FILES_CHROME, room.height))
}

/// The list's area round its `rows`, without the scroll bar: where the context menu opens in.
pub(super) fn area(rows: Rectangle) -> Rectangle {
    let (vertical, horizontal) = FILES_PADDING;
    rows.expand([vertical, horizontal])
}

/// The words of a row for whoever cannot see it.
fn name(pane: &Pane) -> impl Fn(usize) -> String {
    |row| {
        let entry = pane.entry_index(row).and_then(|at| pane.entries().get(at));
        entry.map_or_else(|| t!("panel.parent").to_owned(), |entry| entry.name.clone())
    }
}

impl App {
    /// The mask prompt of Num+ and Num-: its field, and below it the box "Also folders" and the
    /// newest kept masks in the room it leaves.
    fn mask_prompt<'a>(
        &'a self,
        field: Element<'a, Message>,
        folders: FoldersBox,
        tokens: &'static Tokens,
    ) -> Element<'a, Message> {
        let also_folders =
            layout::check(t!("prompt.folders"), folders.on(), folders.known(), |on| {
                Message::PromptFolders(FoldersMsg::Set(on))
            });
        let below = row![
            also_folders,
            container(self.recent_masks(tokens))
                .width(Length::Fill)
                .clip(true),
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        // Marked as a dialog card: Tab walks its focus ring, and Alt with the box's letter ticks it.
        let card = container(column![field, below].spacing(6))
            .id(theme::DIALOG_ID)
            .padding([4, 12]);
        column![divider(tokens), card].into()
    }

    /// The newest kept masks below the mask prompt's field; a click takes one.
    fn recent_masks(&self, tokens: &'static Tokens) -> Element<'_, Message> {
        let masks = self.mask_history.iter().take(RECENT_MASKS).map(|mask| {
            mouse_area(
                cell(mask.as_str(), theme::UI_FONT)
                    .size(theme::STATUS_SIZE)
                    .color(tokens.accent_text),
            )
            .on_press(Message::PromptRecall(mask.clone()))
            .into()
        });
        row(masks).spacing(10).into()
    }
}

fn status_text<'a>(pane: &'a Pane, tokens: &'static Tokens) -> Element<'a, Message> {
    let (message, color) = match (&pane.error, &pane.transfer_hint) {
        (Some(error), _) => (error.clone(), tokens.status.danger),
        // The device takes a file: its list is as it was before the transfer (RC-110-16).
        (None, Some(hint)) => (hint.clone(), tokens.accent_text),
        // Nothing was read, so there is nothing to count (RC-130-14).
        (None, None) if pane.state.unconnected => {
            (t!("panel.not_connected").to_owned(), tokens.text_secondary)
        }
        (None, None) if pane.state.listing.is_some() => {
            let count = crate::format::count(pane.state.entries.len() as u64);
            (t!("panel.reading", count = count), tokens.text_secondary)
        }
        (None, None) => {
            let sums = pane.summary();
            let text = Counted::now().panel_status(
                (
                    crate::format::size(sums.selected_bytes),
                    crate::format::size(sums.bytes),
                ),
                (sums.selected_files as u64, sums.files as u64),
                (sums.selected_dirs as u64, sums.dirs as u64),
            );
            (text, tokens.text_secondary)
        }
    };
    let hidden = if pane.state.show_hidden {
        t!("panel.hidden_shown")
    } else {
        t!("panel.hidden_off")
    };
    // Cut at its end in the room the branch and the switch leave; they stay whole (RC-110-17).
    let message = fit::status_message(message, theme::STATUS_SIZE, color, tokens);
    let toggle = mouse_area(
        cell(hidden, theme::UI_FONT)
            .size(theme::STATUS_SIZE)
            .color(tokens.accent_text),
    )
    .on_press(Message::ToggleHidden);
    // The branch stands right, before the hidden-files switch (RC-100-97).
    let git = git_marks::status_part(pane.state.git.as_deref(), tokens);
    row![message].push(git).push(toggle).spacing(8).into()
}

/// The columns of `pane`'s full view, the rows' and the header's.
fn shown_columns(pane: &Pane, resize: &Resize) -> Vec<Shown> {
    match pane.state.mode {
        ListMode::Comments => return shown::custom(&ColumnSetSpec::comments(), None),
        ListMode::Custom { set } => {
            // A set not known (deleted, not read yet) shows the full view.
            if let Some(found) = resize.set(set) {
                let shown = shown::custom(&found.spec, Some(set));
                return plugin_cell::named(shown, resize.content.catalogue());
            }
        }
        ListMode::Full | ListMode::Brief | ListMode::Thumbnails => {}
    }
    let widths = &resize.columns;
    let owner = widths.owner && probe(pane, |entry| entry.owner.is_some());
    let columns = columns(pane.state.archive.is_some(), shows_rights(pane), owner);
    shown::full(&columns, widths)
}

/// Whether `pane`'s rows carry the rights column: on a server, whose rights matter there. An
/// FTP server that lists none (a Windows one, a DOS listing) gets no empty column.
fn shows_rights(pane: &Pane) -> bool {
    match pane.state.path.backend {
        BackendId::Sftp { .. } => true,
        BackendId::Ftp { .. } => probe(pane, |entry| entry.attributes.mode.is_some()),
        _ => false,
    }
}

/// Whether one of `pane`'s first [`PROBE`] entries has `what`: a column a backend fills or not
/// shows by them, so the answer costs the same in any folder.
fn probe(pane: &Pane, what: impl Fn(&Entry) -> bool) -> bool {
    pane.state.entries.iter().take(PROBE).any(what)
}

/// How many entries are looked at for a column the backend may not fill (rights, owner).
const PROBE: usize = 64;

pub(super) fn divider(tokens: &'static Tokens) -> Element<'static, Message> {
    container(Space::new().width(Length::Fill).height(1))
        .style(move |_| theme::divider(tokens))
        .into()
}

#[cfg(test)]
#[path = "file_list_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "file_list/window_tests.rs"]
mod window_tests;
