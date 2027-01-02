//! The thumbnails' grid (RC-100-89): square tiles in lines, the picture's thumbnail - or the
//! entry's icon, large, while it loads and where there is none - over the name, shortened as the
//! lists shorten it with the whole name in a tooltip (`docs/design.md`). Only the lines in sight
//! are built. Cursor and marks colour the tile as they colour a row;
//! a click, a double click and the right button act as on a row. Ctrl and the wheel zoom
//! (`thumbnails.rs`).

use iced::{
    Alignment, ContentFit, Element, Length,
    widget::{
        Space, column, container,
        image::{FilterMethod, Image},
    },
};
use rc_engine::PanelId;
use rcubes::{list::Keys, look, tiles::Tiles};

use super::{name, on_file, rows::sized, seen};
use crate::{
    app::{App, Message, context_menu, panel::Pane, thumbnails::TILE_PAD},
    i18n::t,
    theme::{self, Tokens, cubes::lists, fit, fonts},
};

/// The largest an icon is drawn in a tile.
const MAX_ICON: f32 = 64.0;

impl App {
    /// The files of `side` as tiles, in lines.
    pub(super) fn grid(&self, side: PanelId, tokens: &'static Tokens) -> Element<'_, Message> {
        let pane = self.pane(side);
        let cell = self.thumbnails.cell();
        let keys = Keys::new(pane.rows(), |row| row);
        let tile = move |at: usize, _| self.tile(pane, side, at, tokens);
        Tiles::new("panel.files", keys, pane.drawn(), name(pane), tile)
            .id(context_menu::list_id(side))
            // Not wider in a wide panel: what is left stays empty.
            .shape(look::Tiles::new(cell.width, cell.height - cell.width).fixed())
            .look(lists::files(tokens, cell.height, 0.0))
            .on_event(on_file(side, true))
            .top(pane.top(), move |row| Message::ScrollTo(side, row))
            .on_room(move |room| seen(side, room))
            .chosen_by(|row| pane.is_selected(row))
            .keeps_choice()
            .tile_style(move |row, _, _| self.tile_style(side, row, tokens))
            .into()
    }

    /// The colours of the tile of `row`, without a stripe; a name being typed changes nothing.
    fn tile_style(&self, side: PanelId, row: usize, tokens: &'static Tokens) -> look::RowStyle {
        let state = self.row_state(side, row);
        lists::file(tokens, (state.cursor, state.active), state.selected, false)
    }

    /// The tile of `at`, a row of `pane`: `..` or an entry.
    fn tile(
        &self,
        pane: &Pane,
        side: PanelId,
        at: usize,
        tokens: &'static Tokens,
    ) -> Element<'_, Message> {
        let fonts = fonts::fonts();
        let font = fonts.list;
        let cell = self.thumbnails.cell();
        let side_px = self.thumbnails.size() as f32;
        let dir = &pane.state.path;
        let entry = pane.entry_index(at).map(|index| &pane.entries()[index]);
        let picture: Element<'_, Message> =
            match entry.and_then(|entry| self.thumbnails.of(dir, entry)) {
                Some(tile) => Image::new(tile)
                    .width(side_px)
                    .height(side_px)
                    .content_fit(ContentFit::ScaleDown)
                    .filter_method(FilterMethod::Linear)
                    .into(),
                None => match self.icons.of(dir, entry) {
                    Some(icon) => {
                        let shown = (side_px / 2.0).clamp(16.0, MAX_ICON);
                        Image::new(icon)
                            .width(shown)
                            .height(shown)
                            .filter_method(FilterMethod::Linear)
                            .into()
                    }
                    None => Space::new().into(),
                },
            };
        let picture = container(picture)
            .width(side_px)
            .height(side_px)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center);
        let selected = pane.is_selected(at);
        let tile_height = tile_editor_height();
        let label: Element<'_, Message> = match self.rename_field(side, at, tile_height) {
            Some(field) => container(field)
                .padding([0, 6])
                .style(move |_| theme::row(tokens, true, true, false))
                .into(),
            None => {
                let full = entry.map_or_else(|| t!("panel.parent").to_owned(), |e| e.name.clone());
                let room = side_px;
                let shown = if fonts.names.cut_end {
                    font.shorten_end(&full, room)
                } else {
                    font.shorten(&full, room)
                };
                let shortened = shown != full.as_str();
                let rule = entry.and_then(|entry| {
                    theme::colour_rules::name_colour(&entry.name, entry.is_dir_like(), tokens.dark)
                });
                let text = sized(shown.into_owned(), font.font, font.size);
                let text = match (selected, rule) {
                    (true, _) => text.color(tokens.marked),
                    (false, Some(rule)) => text.color(rule),
                    (false, None) => text,
                };
                let text = container(text)
                    .width(Length::Fill)
                    .align_x(Alignment::Center)
                    .clip(true);
                if shortened {
                    fit::tip_after(text, full, fonts.names.tip_delay, tokens)
                } else {
                    text.into()
                }
            }
        };
        container(column![picture, label].align_x(Alignment::Center))
            .width(cell.width)
            .height(cell.height)
            .padding(TILE_PAD)
            .clip(true)
            .into()
    }
}

/// The height of a tile's name editor: one label line, whatever the list's row spacing.
pub(super) fn tile_editor_height() -> f32 {
    theme::ROW_HEIGHT
}
