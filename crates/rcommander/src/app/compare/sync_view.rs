//! Drawing the synchronize-dirs dialog over the whole window: both folders, the form, the
//! filter, where the comparison stands, the rows on screen - name, both sides' size and date, the
//! action between them - and the row of buttons; the confirmation over it all is
//! `sync_confirm_view.rs`.

use std::fmt;

use iced::{
    Alignment, Color, Element, Length,
    alignment::Horizontal,
    widget::{Column, column, container, mouse_area, row, sensor, stack},
};
use rc_engine::{
    PluginField,
    sync::{
        FieldVerdict, ItemKind, PairState, RowFilter, SyncAction, SyncItem, SyncMode, SyncSummary,
    },
};
use rcubes::{float::Select, focus::Marked, input};

use super::{
    CompareMsg, Flag, Phase, SyncDialog,
    diff_view::{button, path},
    sync_confirm_view::question,
    wrap,
};
use crate::{
    app::Message,
    format,
    i18n::{counted::Counted, error_text, t},
    theme::{
        self, Tokens,
        fit::{self, line},
        focus,
        icon::Icon,
        layout,
    },
};

const SIZE_WIDTH: f32 = 90.0;
const DATE_WIDTH: f32 = 128.0;
const ACTION_WIDTH: f32 = 80.0;

/// The rows that fit a list of `height`.
pub fn rows_for(height: f32) -> usize {
    (height / theme::ROW_HEIGHT).floor().max(1.0) as usize
}

/// A mode for the pick list, with its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Mode(SyncMode);

const MODES: [Mode; 5] = [
    Mode(SyncMode::Both),
    Mode(SyncMode::LeftToRight),
    Mode(SyncMode::RightToLeft),
    Mode(SyncMode::MirrorToRight),
    Mode(SyncMode::MirrorToLeft),
];

impl fmt::Display for Mode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self.0 {
            SyncMode::Both => t!("sync.mode_both"),
            SyncMode::LeftToRight => t!("sync.mode_left_to_right"),
            SyncMode::RightToLeft => t!("sync.mode_right_to_left"),
            SyncMode::MirrorToRight => t!("sync.mode_mirror_to_right"),
            SyncMode::MirrorToLeft => t!("sync.mode_mirror_to_left"),
        })
    }
}

/// A plugin's field for the pick list, with its name; `None` compares without one.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ByField(Option<PluginField>, String);

impl fmt::Display for ByField {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.1)
    }
}

/// The dialog over everything else, the confirmation over the dialog.
pub fn overlay<'a>(dialog: &'a SyncDialog, tokens: &'static Tokens) -> Element<'a, Message> {
    let head = Message::titled_head(t!("sync.title"));
    let shown = theme::large_dialog(head, body(dialog, tokens), tokens);
    match question(dialog, tokens) {
        Some(question) => stack![shown, question].into(),
        None => shown,
    }
}

/// The folders, the form, the rows and the buttons: the card's content over the window, the
/// whole of the compare window of its own (RC-080-15).
pub fn body<'a>(dialog: &'a SyncDialog, tokens: &'static Tokens) -> Element<'a, Message> {
    let folders = row![path(&dialog.left, tokens), path(&dialog.right, tokens)].spacing(8);
    column![
        folders,
        form(dialog, tokens),
        filters(dialog.filter, tokens),
        status(dialog, tokens),
        list(dialog, tokens),
        buttons(dialog),
    ]
    .spacing(10)
    .into()
}

fn form<'a>(dialog: &'a SyncDialog, tokens: &'static Tokens) -> Element<'a, Message> {
    let form = &dialog.form;
    let switch = |label: &'static str, on: bool, which: Flag| {
        layout::check(label, on, true, move |on| {
            wrap(CompareMsg::SyncFlag(which, on))
        })
    };
    let choose = |mode: Mode| wrap(CompareMsg::SyncMode(mode.0));
    let mode_label = t!("sync.mode");
    let mode = Select::new(
        Marked::parse(mode_label),
        MODES,
        Some(Mode(form.mode)),
        choose,
    )
    .look(theme::cubes::choice())
    .width(230);
    let mode = layout::keyed(
        focus::Stop::pick(
            mode,
            mode_label,
            focus::moves(&MODES, Some(&Mode(form.mode)), &choose),
        ),
        mode_label,
    );
    let (tolerance_label, masks_label) = (t!("sync.tolerance"), t!("sync.masks"));
    let tolerance = input::field(Marked::parse(tolerance_label), &form.tolerance)
        .placeholder("2")
        .look(theme::cubes::field())
        .on_input(|text| wrap(CompareMsg::SyncTolerance(text)))
        .width(60);
    let tolerance = layout::keyed(
        focus::Stop::field(tolerance, tolerance_label),
        tolerance_label,
    );
    let masks = input::field(Marked::parse(masks_label), &form.masks)
        .placeholder(t!("sync.masks_all"))
        .look(theme::cubes::field())
        .on_input(|text| wrap(CompareMsg::SyncMasks(text)));
    let masks = layout::keyed(focus::Stop::field(masks, masks_label), masks_label);
    let tolerance_label = layout::caption(
        tolerance_label,
        dialog.invalid.then_some(tokens.status.danger),
    );
    let mut settings = column![
        row![
            layout::caption(mode_label, None),
            mode,
            switch(t!("sync.subdirs"), form.subdirs, Flag::Subdirs),
            switch(t!("sync.by_content"), form.by_content, Flag::ByContent),
            switch(t!("sync.ignore_date"), form.ignore_date, Flag::IgnoreDate),
            switch(
                t!("sync.ignore_dst_hour"),
                form.ignore_dst_hour,
                Flag::IgnoreDstHour
            ),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        // Wider than the window at its smallest, in every language (RC-130-26).
        .wrap(),
        row![
            tolerance_label,
            tolerance,
            layout::caption(masks_label, None),
            masks
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    ]
    .spacing(8);
    if let Some(field) = by_field(dialog) {
        settings = settings.push(field);
    }
    settings.into()
}

/// The plugin's field files are compared by; nothing while no content plugin offers one.
fn by_field(dialog: &SyncDialog) -> Option<Element<'_, Message>> {
    if dialog.fields.is_empty() {
        return None;
    }
    let off = ByField(None, t!("sync.by_field_off").to_owned());
    let offered = dialog.fields.iter();
    let options: Vec<ByField> = std::iter::once(off)
        .chain(offered.map(|(field, name)| ByField(Some(*field), name.clone())))
        .collect();
    let chosen = options
        .iter()
        .find(|option| option.0 == dialog.form.by_field)
        .cloned();
    let choose = |choice: ByField| wrap(CompareMsg::SyncField(choice.0));
    let label = t!("sync.by_field");
    let moves = focus::moves(&options, chosen.as_ref(), &choose);
    let pick = Select::new(Marked::parse(label), options, chosen, choose)
        .look(theme::cubes::choice())
        .width(320);
    let pick = layout::keyed(focus::Stop::pick(pick, label, moves), label);
    let shown = row![layout::caption(label, None), pick]
        .spacing(12)
        .align_y(Alignment::Center);
    Some(shown.into())
}

/// Compare (Enter; Stop while it runs) as the primary, Synchronize and Close beside it.
fn buttons(dialog: &SyncDialog) -> Element<'_, Message> {
    let comparing = dialog.phase == Phase::Comparing;
    let compare = if comparing {
        layout::primary_icon_button(
            Icon::Stop,
            t!("sync.stop"),
            Some(wrap(CompareMsg::SyncStop)),
        )
    } else {
        layout::primary_icon_button(
            Icon::Compare,
            t!("sync.compare"),
            Some(wrap(CompareMsg::SyncCompare)),
        )
    };
    let can_run = dialog.plan.is_some() && !comparing && dialog.phase != Phase::Starting;
    layout::button_row(
        Some(compare),
        [
            button(
                Icon::Synchronize,
                t!("sync.synchronize"),
                can_run.then_some(CompareMsg::SyncAsk),
            ),
            layout::secondary_icon_button(
                Icon::Close,
                t!("sync.close"),
                Some(wrap(CompareMsg::SyncClose)),
            ),
        ],
        [],
    )
}

fn filters<'a>(current: RowFilter, tokens: &'static Tokens) -> Element<'a, Message> {
    let tab = |label: &'static str, filter: RowFilter| {
        let chosen = filter == current;
        let shown = container(line(label))
            .padding([4, 12])
            .style(move |_| theme::row(tokens, chosen, true, false));
        // focus-ring: pointer only (a tab of the filter pick stop below)
        mouse_area(shown).on_press(wrap(CompareMsg::SyncFilter(filter)))
    };
    let tabs = row![
        tab(t!("sync.show_differences"), RowFilter::Differences),
        tab(t!("sync.show_all"), RowFilter::All),
        tab(t!("sync.show_equal"), RowFilter::Equal),
        tab(t!("sync.show_left_only"), RowFilter::LeftOnly),
        tab(t!("sync.show_right_only"), RowFilter::RightOnly),
    ]
    .spacing(6);
    // The filters are one stop of the ring; the arrows choose (RC-080-16).
    focus::pick(
        tabs,
        "sync.filters",
        &[
            RowFilter::Differences,
            RowFilter::All,
            RowFilter::Equal,
            RowFilter::LeftOnly,
            RowFilter::RightOnly,
        ],
        Some(&current),
        |filter| wrap(CompareMsg::SyncFilter(filter)),
    )
}

/// Where the comparison stands; with a plan, what it found and what it would do.
fn status<'a>(dialog: &SyncDialog, tokens: &'static Tokens) -> Element<'a, Message> {
    let (message, color) = match (&dialog.phase, dialog.summary()) {
        _ if dialog.invalid => (
            t!("sync.invalid_tolerance").to_owned(),
            tokens.status.danger,
        ),
        (Phase::Idle, _) => (t!("sync.idle").to_owned(), tokens.text_secondary),
        (Phase::Comparing, _) => (t!("sync.comparing").to_owned(), tokens.text_secondary),
        (Phase::Starting, _) => (t!("sync.starting").to_owned(), tokens.text_secondary),
        (Phase::Nothing, summary) => (nothing(summary, dialog), tokens.accent_text),
        (Phase::Failed(code), _) => (error_text(code), tokens.status.danger),
        (Phase::Ready, Some(summary)) => (found(&summary, dialog), tokens.accent_text),
        (Phase::Ready, None) => (String::new(), tokens.accent_text),
    };
    fit::prose(message).color(color).into()
}

/// What the comparison found and how to change it, one whole sentence each (RC-110-86).
fn found(summary: &SyncSummary, dialog: &SyncDialog) -> String {
    let mut text = vec![Counted::now().sync_found([
        summary.equal,
        summary.left_newer + summary.right_newer + summary.different + summary.kind_mismatch,
        summary.left_only,
        summary.right_only,
    ])];
    text.extend(not_known(summary, dialog));
    if summary.not_by_field > 0 {
        let count = format::count(summary.not_by_field);
        text.push(t!("sync.not_by_field", count = count));
    }
    if summary.only_by_field > 0 {
        let count = format::count(summary.only_by_field);
        text.push(t!("sync.only_by_field", count = count));
    }
    text.push(t!("sync.hint").to_owned());
    text.join(" ")
}

/// That no row has an action, with what the comparison does not know.
fn nothing(summary: Option<SyncSummary>, dialog: &SyncDialog) -> String {
    let mut text = vec![t!("sync.nothing").to_owned()];
    text.extend(summary.iter().flat_map(|found| not_known(found, dialog)));
    text.join(" ")
}

/// What the comparison left out, and what it therefore leaves alone (RC-130-26).
fn not_known(summary: &SyncSummary, dialog: &SyncDialog) -> Vec<String> {
    let mut text = Vec::new();
    let skipped = dialog.plan.as_ref().map_or(0, |plan| plan.skipped);
    if skipped > 0 {
        text.push(t!("sync.skipped", count = format::count(skipped)));
    }
    if summary.not_compared > 0 {
        let count = format::count(summary.not_compared);
        text.push(t!("sync.not_compared", count = count));
    }
    if summary.unsure > 0 {
        text.push(t!("sync.unsure", count = format::count(summary.unsure)));
    }
    text
}

/// The header and the rows on screen; the wheel scrolls, the list reports its size.
fn list<'a>(dialog: &'a SyncDialog, tokens: &'static Tokens) -> Element<'a, Message> {
    let secondary = |label: &'static str| line(label).color(tokens.text_secondary);
    let header = row![
        secondary(t!("sync.column_name")).width(Length::Fill),
        secondary(t!("column.size"))
            .width(SIZE_WIDTH)
            .align_x(Horizontal::Right),
        secondary(t!("column.date")).width(DATE_WIDTH),
        secondary(t!("sync.column_action"))
            .width(ACTION_WIDTH)
            .align_x(Horizontal::Center),
        secondary(t!("column.date")).width(DATE_WIDTH),
        secondary(t!("column.size"))
            .width(SIZE_WIDTH)
            .align_x(Horizontal::Right),
    ]
    .spacing(8)
    .padding([0, 6]);
    let rows = dialog
        .visible()
        .filter_map(|at| list_row(dialog, at, tokens));
    let rows = container(Column::with_children(rows))
        .width(Length::Fill)
        .height(Length::Fill)
        .clip(true);
    let rows = mouse_area(rows).on_scroll(|delta| {
        wrap(CompareMsg::SyncScroll(theme::wheel::rows(
            delta,
            theme::ROW_HEIGHT,
        )))
    });
    let rows = sensor(rows)
        .on_show(|size| wrap(CompareMsg::SyncViewport(size)))
        .on_resize(|size| wrap(CompareMsg::SyncViewport(size)));
    // The rows are one stop of the ring; the dialog moves their cursor with the arrows.
    let rows = focus::choice(rows, "sync.rows", None, None);
    column![header, rows].spacing(4).height(Length::Fill).into()
}

fn list_row<'a>(
    dialog: &'a SyncDialog,
    at: usize,
    tokens: &'static Tokens,
) -> Option<Element<'a, Message>> {
    let (_, shown) = dialog.row(at)?;
    let (symbol, color) = action(shown.action, shown.state, tokens);
    let symbol = if shown.field == Some(FieldVerdict::NotComparable) {
        t!("sync.not_by_field_mark", action = symbol)
    } else {
        symbol.to_owned()
    };
    let symbol = container(line(symbol).color(color))
        .width(ACTION_WIDTH)
        .align_x(Horizontal::Center);
    // focus-ring: pointer only (a row's action; Space on the rows stop cycles it)
    let symbol = mouse_area(symbol).on_press(wrap(CompareMsg::SyncCycle(at)));
    let cells = row![
        fit::path_cell(shown.path.display().to_string(), 1, false, tokens),
        line(size(shown.left.as_ref()))
            .width(SIZE_WIDTH)
            .align_x(Horizontal::Right),
        line(date(shown.left.as_ref())).width(DATE_WIDTH),
        symbol,
        line(date(shown.right.as_ref())).width(DATE_WIDTH),
        line(size(shown.right.as_ref()))
            .width(SIZE_WIDTH)
            .align_x(Horizontal::Right),
    ]
    .spacing(8)
    .padding([0, 6])
    .align_y(Alignment::Center);
    let cursor = at == dialog.rows.cursor();
    let framed = container(cells)
        .height(theme::ROW_HEIGHT)
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .clip(true)
        .style(move |_| theme::striped_row(tokens, cursor, true, false, theme::alternate(at)));
    Some(
        // focus-ring: pointer only (a row of the rows stop)
        mouse_area(framed)
            .on_press(wrap(CompareMsg::SyncClick(at)))
            .on_double_click(wrap(CompareMsg::SyncOpen(at)))
            .into(),
    )
}

fn size(item: Option<&SyncItem>) -> String {
    match item {
        Some(item) if item.kind == ItemKind::Dir => t!("panel.dir_marker").to_owned(),
        Some(item) => format::size(item.size),
        None => String::new(),
    }
}

fn date(item: Option<&SyncItem>) -> String {
    item.map_or_else(String::new, |item| format::date(item.modified))
}

/// A row's action as drawn; without one, how the two sides compare.
fn action(action: SyncAction, state: PairState, tokens: &'static Tokens) -> (&'static str, Color) {
    match action {
        SyncAction::CopyToRight => (t!("sync.action_copy_right"), tokens.accent_text),
        SyncAction::CopyToLeft => (t!("sync.action_copy_left"), tokens.accent_text),
        SyncAction::DeleteRight => (t!("sync.action_delete_right"), tokens.status.danger),
        SyncAction::DeleteLeft => (t!("sync.action_delete_left"), tokens.status.danger),
        SyncAction::None => match state {
            PairState::Equal => (t!("sync.state_equal"), tokens.text_secondary),
            PairState::LeftOnly | PairState::RightOnly => ("", tokens.text_secondary),
            PairState::NotCompared => (t!("sync.state_not_compared"), tokens.status.danger),
            _ => (t!("sync.state_different"), tokens.text_secondary),
        },
    }
}

#[cfg(test)]
#[path = "sync_view_tests.rs"]
mod tests;
