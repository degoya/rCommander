//! A file list's cells: an entry's or `..`'s in the full view, a name in the brief view. Every cell
//! is clipped to its column (`docs/design.md`, Tables): a name too long for its column is
//! shortened at its end or in the middle (`appearance.name_cut`), the whole name in a tooltip
//! after `appearance.name_tip_delay`; the fixed columns keep their widths.
//! The cells are in the list's chosen font (RC-010-17).
//! The widths come in from the list (`columns::split_shown`), worked out once for all its rows.
//! A name cell ends in its entry's git mark, an ignored entry is dimmed (`git_marks.rs`).

use iced::{
    Alignment, Color, Element, Font, Length,
    widget::{Space, container, image::Handle, row, text},
};
use rc_engine::{ArchiveInfo, DirSize, Entry, PanelId, git::GitMark};

use super::{
    columns::{BRIEF_PILL_GAP, Column, ICON_GAP, PILL_WIDTH, name_room},
    git_marks,
    plugin_cell::PluginCells,
};
use crate::{
    app::{Message, archive_view, drag::name_area, panel},
    i18n::t,
    theme::{
        self, Tokens, fit,
        fonts::{AreaFont, Names},
    },
};

#[derive(Debug, Clone, Copy)]
pub(super) struct RowState {
    pub cursor: bool,
    pub active: bool,
    pub selected: bool,
    /// The list's font.
    pub font: AreaFont,
    /// How a name too long for its column is shortened.
    pub names: Names,
    /// The panel and the row, for a press on the name (RC-120-03).
    pub at: (PanelId, usize),
}

/// What a row shows of an entry beyond the entry itself: inside an archive what it says about
/// it, a folder's counted size, the entry's comment where the panel read them (RC-100-90), its
/// git mark (RC-100-97).
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct About<'a> {
    pub archive: Option<&'a ArchiveInfo>,
    pub counted: Option<&'a DirSize>,
    pub comment: Option<&'a str>,
    pub git: Option<GitMark>,
    pub plugins: PluginCells<'a>,
}

/// The text of `entry` in a `column` of the full view beside the name, `width` wide: inside an
/// archive its packed size, for a folder its counted size (Space, Alt+Shift+Enter) when it has one,
/// its comment ([`About`]). `..`, which is no entry, is drawn like a directory.
pub(super) fn value_cell<'a>(
    entry: Option<&Entry>,
    about: About<'_>,
    state: RowState,
    (column, width): (Column, f32),
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let value = match entry {
        Some(entry) => value(entry, about, state, (column, width)),
        None if column == Column::Size => t!("panel.dir_marker").to_owned(),
        None => String::new(),
    };
    let secondary = secondary(state, tokens);
    let rule = entry.and_then(|entry| rule(entry, tokens));
    let colour = value_colour(column, rule, state.selected, secondary);
    sized(value, state.font.font, state.font.size)
        .color(colour)
        .into()
}

fn value(
    entry: &Entry,
    about: About<'_>,
    state: RowState,
    (column, width): (Column, f32),
) -> String {
    let info = || about.archive.and_then(|archive| archive.get(&entry.name));
    match column {
        Column::Name => String::new(),
        Column::Ext => panel::ext(entry).to_owned(),
        Column::Size => match about.counted {
            _ if !entry.is_dir_like() => crate::format::size(entry.size),
            Some(DirSize::Bytes(bytes)) => crate::format::size(*bytes),
            Some(DirSize::Counting) => t!("panel.dir_counting").to_owned(),
            None => t!("panel.dir_marker").to_owned(),
        },
        Column::Packed => archive_view::packed(info()),
        Column::Date => crate::format::date(entry.modified),
        Column::Rights => crate::format::rights(&entry.kind, entry.attributes.mode),
        Column::Owner => owner(entry, width, state),
        Column::Created => crate::format::date(entry.created),
        Column::Accessed => crate::format::date(entry.accessed),
        Column::Attributes => crate::format::attributes(entry),
        Column::User => owned(entry, width, state, |owner| &owner.user),
        Column::Group => owned(entry, width, state, |owner| &owner.group),
        Column::Comment => about
            .comment
            .map(|comment| comment.replace('\n', " "))
            .unwrap_or_default(),
        Column::Git => git_marks::word(about.git).to_owned(),
        Column::Plugin(field) => about.plugins.text(&entry.name, &field),
    }
}

/// The name of `entry`, or `..`, in its column of the full view, `width` wide: with its icon, the
/// marks an archive gives it - encrypted, unsafe stored name - and its git mark. `whole` is with the
/// extension.
pub(super) fn name_cell<'a>(
    entry: Option<&Entry>,
    icon: Option<Handle>,
    about: About<'_>,
    state: RowState,
    (whole, width): (bool, f32),
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let info = entry
        .zip(about.archive)
        .and_then(|(entry, archive)| archive.get(&entry.name));
    let (mark, warn) = archive_view::marks(info);
    let parent = t!("panel.parent");
    let full = entry.map_or(parent, |entry| &entry.name);
    let shown = entry
        .filter(|_| !whole)
        .map_or(full, |entry| panel::stem(entry));
    let badge = entry.and_then(|entry| git_marks::badge(about.git, entry.is_dir_like(), tokens));
    let room =
        name_room(width, icon.is_some()) - state.font.width(&mark) - badge_width(badge, state);
    let look = (
        state,
        entry.and_then(|entry| rule(entry, tokens)),
        git_marks::dimmed(about.git),
    );
    let secondary = secondary(state, tokens);
    let name = shortened_name(shown, full, room, look, tokens, |name| {
        let mark = sized(mark, state.font.font, state.font.size);
        if warn {
            // The stored name was unsafe: name and marks are drawn as a warning.
            row![
                name.color(tokens.status.danger),
                mark.color(tokens.status.danger)
            ]
        } else {
            row![name, mark.color(secondary)]
        }
    });
    let name = with_badge(name, badge, state);
    let hidden = state.names.mark_hidden && entry.is_some_and(is_hidden);
    let (side, row) = state.at;
    name_area(named(icon, hidden, name, tokens), side, row)
}

/// The colour a rule by file type gives the name of `entry` (RC-100-43).
fn rule(entry: &Entry, tokens: &Tokens) -> Option<Color> {
    theme::colour_rules::name_colour(&entry.name, entry.is_dir_like(), tokens.dark)
}

/// The quieter colour of what stands beside a name.
fn secondary(state: RowState, tokens: &Tokens) -> Color {
    if state.selected {
        tokens.marked
    } else {
        tokens.list_text_secondary
    }
}

/// `user:group` as `chown` writes it, shortened in the middle when a long name does not fit
/// the column `width` wide (`docs/design.md`); empty where the backend names no owner.
fn owner(entry: &Entry, width: f32, state: RowState) -> String {
    let Some(owner) = &entry.owner else {
        return String::new();
    };
    let text = format!("{}:{}", owner.user, owner.group);
    state.font.shorten(&text, width).into_owned()
}

/// A part of the owner - the user or the group - shortened in the middle to the column `width`;
/// empty where the backend names no owner.
fn owned(
    entry: &Entry,
    width: f32,
    state: RowState,
    part: impl Fn(&rc_vfs::Owner) -> &String,
) -> String {
    entry.owner.as_ref().map_or_else(String::new, |owner| {
        state.font.shorten(part(owner), width).into_owned()
    })
}

/// The accent pill left of the cursor's row in the active panel.
pub(super) fn pill(state: RowState, tokens: &'static Tokens) -> Element<'static, Message> {
    container(Space::new().width(PILL_WIDTH).height(14))
        .style(move |_| {
            if state.cursor && state.active {
                theme::pill(tokens)
            } else {
                container::Style::default()
            }
        })
        .into()
}

/// The colour of a fixed column's text: the extension takes the colour a rule by file type gives
/// the name, as it belongs to it (owner, 2026-10-22); a marked row and every other column keep
/// `secondary`.
fn value_colour(column: Column, rule: Option<Color>, selected: bool, secondary: Color) -> Color {
    match rule {
        Some(rule) if column == Column::Ext && !selected => rule,
        _ => secondary,
    }
}

/// A name in the brief view: a directory in brackets, as in Total Commander; `None` is `..`.
/// `room` is the name's width in its column; `git` the entry's git mark.
pub(super) fn brief_cell<'a>(
    entry: Option<&Entry>,
    icon: Option<Handle>,
    state: RowState,
    git: Option<GitMark>,
    room: f32,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let label = match entry {
        Some(entry) if entry.is_dir_like() => t!("panel.brief_dir", name = entry.name),
        Some(entry) => entry.name.clone(),
        None => t!("panel.brief_dir", name = t!("panel.parent")),
    };
    let rule = entry.and_then(|entry| rule(entry, tokens));
    let folder = entry.is_none_or(Entry::is_dir_like);
    let badge = git_marks::badge(git, folder, tokens);
    let room = room - badge_width(badge, state);
    let dim = git_marks::dimmed(git);
    let name = shortened_name(&label, &label, room, (state, rule, dim), tokens, |name| {
        row![name]
    });
    let name = with_badge(name, badge, state);
    let hidden = state.names.mark_hidden && entry.is_some_and(is_hidden);
    row![pill(state, tokens), named(icon, hidden, name, tokens)]
        .spacing(BRIEF_PILL_GAP)
        .align_y(Alignment::Center)
        .into()
}

/// `name` in its column, `room` wide: shortened at its end or in the middle when it does not fit
/// in the list's font (the whole `full` name then in a tooltip after the delay), clipped at the
/// column's edge either way.
/// `parts` puts the name's text into its row (with the archive marks); `rule` is the colour a
/// rule by file type gives the name.
fn shortened_name<'a>(
    name: &str,
    full: &str,
    room: f32,
    (state, rule, dim): (RowState, Option<Color>, bool),
    tokens: &'static Tokens,
    parts: impl FnOnce(text::Text<'a>) -> iced::widget::Row<'a, Message>,
) -> Element<'a, Message> {
    // Unmeasured (0): the whole name, clipped.
    let shown = match (room > 0.0, state.names.cut_end) {
        (true, true) => state.font.shorten_end(name, room),
        (true, false) => state.font.shorten(name, room),
        (false, _) => name.into(),
    };
    let shortened = shown != name;
    // A marked name changes its colour only, as in Total Commander: a heavier weight the chosen
    // font lacks would be drawn in another font, and the row would jump.
    let text = sized(shown.into_owned(), state.font.font, state.font.size);
    let colour = match (state.selected, rule) {
        (true, _) => Some(tokens.marked),
        (false, Some(rule)) => Some(rule),
        (false, None) => None,
    };
    // An ignored entry's name is dimmed in whatever colour it has (RC-100-97).
    let text = match (colour, dim) {
        (colour, true) => text.color(git_marks::dim(colour.unwrap_or(tokens.list_text))),
        (Some(colour), false) => text.color(colour),
        (None, false) => text,
    };
    let clipped = container(parts(text)).width(Length::Fill).clip(true);
    if shortened {
        fit::tip_after(clipped, full.to_owned(), state.names.tip_delay, tokens)
    } else {
        clipped.into()
    }
}

/// The room a git mark takes at the name cell's right edge.
fn badge_width(badge: Option<(&str, Color)>, state: RowState) -> f32 {
    badge.map_or(0.0, |(symbol, _)| state.font.width(symbol) + BADGE_GAP)
}

/// `name` with the git mark at its cell's right edge, when it has one.
fn with_badge<'a>(
    name: Element<'a, Message>,
    badge: Option<(&'static str, Color)>,
    state: RowState,
) -> Element<'a, Message> {
    match badge {
        Some((symbol, colour)) => row![
            name,
            sized(symbol, state.font.font, state.font.size).color(colour)
        ]
        .spacing(BADGE_GAP)
        .align_y(Alignment::Center)
        .into(),
        None => name,
    }
}

/// The gap between a name and its git mark.
const BADGE_GAP: f32 = 4.0;

/// Whether `entry` is hidden or a system file: what Total Commander marks with `!`.
fn is_hidden(entry: &Entry) -> bool {
    entry.hidden
        || entry
            .attributes
            .windows
            .is_some_and(|flags| flags.hidden || flags.system)
}

/// A name with the row's icon before it, when icons are on; `hidden` marks the icon.
fn named<'a>(
    icon: Option<Handle>,
    hidden: bool,
    name: impl Into<Element<'a, Message>>,
    tokens: &Tokens,
) -> Element<'a, Message> {
    let name: Element<'a, Message> = name.into();
    match icon {
        Some(icon) => row![crate::app::icons::view(icon, hidden, tokens), name]
            .spacing(ICON_GAP)
            .align_y(Alignment::Center)
            .into(),
        None => name,
    }
}

/// One cell at the interface's size: a single line, clipped by its column.
pub(super) fn cell<'a>(content: impl text::IntoFragment<'a>, font: Font) -> text::Text<'a> {
    sized(content, font, theme::TEXT_SIZE)
}

/// One cell at `size`: a single line, clipped by its column, with what cannot be seen spelled out
/// (`ellipsis::visible`, RC-110-62) - a name the list has not measured yet too.
pub(super) fn sized<'a>(
    content: impl text::IntoFragment<'a>,
    font: Font,
    size: f32,
) -> text::Text<'a> {
    text(theme::ellipsis::visible_text(
        content.into_fragment(),
        false,
    ))
    .size(size)
    .font(font)
    .wrapping(text::Wrapping::None)
}

#[cfg(test)]
#[path = "rows_tests.rs"]
mod tests;
