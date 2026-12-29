//! Drawing the results window of the virus check: the counts, the scanner with its signatures and
//! its trial, what has to be said about "no finding"; the list with its filter; what the window
//! asks; one button row. A finding is told by a sign and a word, not by its colour alone, and only
//! the rows in sight are made.

use std::time::SystemTime;

use iced::{
    Alignment, Element, Length,
    widget::{Column, Space, column, container, mouse_area, row, sensor, text, text_input},
};
use rc_engine::{ScanLine, ScanResult, ScannerTest};

use super::{Ask, Fate, ResultsWindow, ScanMsg, Trial, known, results::PATH_FIELD, texts, wrap};
use crate::{
    app::{
        Message,
        browse::{self, PathField},
    },
    format,
    i18n::t,
    theme::{
        self, Tokens,
        fit::{self, line},
        focus,
        icon::{self, Icon},
        layout, settle,
    },
};

const MARK_WIDTH: f32 = 20.0;
const RESULT_WIDTH: f32 = 130.0;
/// The shares of name, folder and detail.
const PORTIONS: [u16; 3] = [3, 4, 4];

/// The window's title.
pub fn title() -> &'static str {
    t!("scan.title")
}

/// The window's content: its own window's whole, or the card's body.
pub fn body<'a>(window: &'a ResultsWindow, tokens: &'static Tokens) -> Element<'a, Message> {
    let report = &window.report;
    let mut head = Column::new()
        .spacing(4)
        .push(line(texts::summary(&report.counts)).font(theme::UI_FONT_STRONG));
    for said in texts::scanner(report.scanner.as_ref(), SystemTime::now()) {
        head = head.push(fit::prose(said));
    }
    for note in texts::notes(report) {
        head = head.push(fit::help_line(note, tokens));
    }
    if window.more > 0 {
        head = head.push(line(t!(
            "scan.more",
            count = format::count(window.more as u64)
        )));
    }
    let mut content = column![
        head,
        trial_row(&shown_trial(window), tokens),
        layout::check(t!("scan.hide_clear"), window.hide_clear, true, |on| wrap(
            ScanMsg::HideClear(on)
        )),
        list(window, tokens),
    ]
    .spacing(10)
    .height(Length::Fill);
    if let Some((said, color)) = status(window, tokens) {
        content = content.push(fit::prose(said).color(color));
    }
    if let Some(ask) = &window.ask {
        content = content.push(asked(window, ask));
    } else {
        content = content.push(fit::help_line(t!("scan.keys"), tokens));
    }
    content.push(buttons(window)).into()
}

/// The window as a large card over the main window.
pub fn overlay<'a>(window: &'a ResultsWindow, tokens: &'static Tokens) -> Element<'a, Message> {
    let body = body(window, tokens);
    theme::large_dialog(Message::titled_head(title()), body, tokens)
}

/// The trial of this moment, else the one the check knew of.
pub(super) fn shown_trial(window: &ResultsWindow) -> Trial {
    match (known::trial(), window.report.trial) {
        (Trial::Untried, Some(trial)) => Trial::Done(ScannerTest {
            scanner: window.report.scanner.clone(),
            trial: Some(trial),
            reason: None,
        }),
        (now, _) => now,
    }
}

/// Where the trial stands, what it will say, and the one button that starts it: also the settings'
/// block.
pub fn trial_row<'a>(trial: &Trial, tokens: &'static Tokens) -> Element<'a, Message> {
    let (said, bad) = texts::trial(trial);
    let mut stands = fit::prose(said);
    if bad {
        stands = stands.color(tokens.status.danger);
    }
    let on = known::on();
    let ready = on && *trial != Trial::Running;
    let hint = if on {
        t!("scan.trial.before")
    } else {
        t!("scan.trial.apply_first")
    };
    row![
        column![stands, fit::help_line(hint, tokens)]
            .spacing(2)
            .width(Length::Fill),
        layout::secondary_icon_button(
            Icon::Test,
            t!("scan.test"),
            ready.then(|| wrap(ScanMsg::Test))
        ),
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .into()
}

/// The last action's line, else what keeps the marked files out of the recycle bin, else how many
/// are marked.
fn status(window: &ResultsWindow, tokens: &'static Tokens) -> Option<(String, iced::Color)> {
    if let Some((note, error)) = &window.note {
        let color = if *error {
            tokens.status.danger
        } else {
            tokens.text
        };
        return Some((note.clone(), color));
    }
    if window.looking {
        return Some((t!("scan.trash.checking").to_owned(), tokens.text_secondary));
    }
    if window.marked.is_empty() {
        return None;
    }
    if window.binless {
        return Some((t!("scan.trash.unavailable").to_owned(), tokens.text));
    }
    let marked = t!(
        "scan.marked",
        count = format::count(window.marked.len() as u64)
    );
    Some((marked, tokens.text_secondary))
}

fn list<'a>(window: &'a ResultsWindow, tokens: &'static Tokens) -> Element<'a, Message> {
    let [name, folder, detail] = PORTIONS;
    let caption =
        |label: &'static str, width: Length| line(label).color(tokens.text_secondary).width(width);
    let header = row![
        Space::new().width(MARK_WIDTH),
        caption(t!("scan.column.result"), Length::Fixed(RESULT_WIDTH)),
        caption(t!("scan.column.name"), Length::FillPortion(name)),
        caption(t!("scan.column.folder"), Length::FillPortion(folder)),
        caption(t!("scan.column.detail"), Length::FillPortion(detail)),
    ]
    .spacing(8)
    .padding([0, 6]);
    let rows = window.list.visible(window.rows()).filter_map(|at| {
        let line = window.report.lines.get(at)?;
        Some(listed(window, at, line, tokens))
    });
    let rows = container(Column::with_children(rows))
        .height(Length::Fill)
        .width(Length::Fill)
        .clip(true);
    let rows = mouse_area(rows).on_scroll(|delta| {
        wrap(ScanMsg::Scroll(theme::wheel::rows(
            delta,
            theme::ROW_HEIGHT,
        )))
    });
    let rows = sensor(rows)
        .on_show(|size| wrap(ScanMsg::Viewport(theme::rows_for(size.height))))
        .on_resize(|size| wrap(ScanMsg::Viewport(theme::rows_for(size.height))));
    let rows = focus::choice(rows, t!("scan.title"), None, None);
    column![header, rows].spacing(4).height(Length::Fill).into()
}

/// One line: its mark, the result, the file and its folder, the detail - or what became of the
/// file since.
fn listed<'a>(
    window: &'a ResultsWindow,
    at: usize,
    file: &'a ScanLine,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let marked = window.marked.contains(&at);
    let path = rc_engine::shown_path(&file.path);
    let name = path
        .file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned();
    let folder = path
        .parent()
        .map(|folder| folder.display().to_string())
        .unwrap_or_default();
    let fate = window.fates.get(&at);
    let detail = fate.map_or_else(|| texts::line(file), texts::fate);
    let over = matches!(fate, Some(Fate::Trashed | Fate::Gone));
    let [name_share, folder_share, detail_share] = PORTIONS;
    let cells = row![
        mark(at, marked, tokens),
        result(&file.result, tokens),
        fit::path_cell(name, name_share, over, tokens),
        fit::path_cell(folder, folder_share, true, tokens),
        fit::cell(detail, detail_share, fate.is_none(), tokens),
    ]
    .spacing(8)
    .padding([0, 6])
    .align_y(Alignment::Center);
    let cursor = at == window.list.cursor();
    let framed = container(cells)
        .height(theme::ROW_HEIGHT)
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .clip(true)
        .style(move |_| theme::striped_row(tokens, cursor, true, marked, theme::alternate(at)));
    // focus-ring: pointer only (a row of a list that is one stop)
    mouse_area(framed)
        .on_press(wrap(ScanMsg::Click(at)))
        .on_double_click(wrap(ScanMsg::Open(at)))
        .into()
}

/// The box a click marks the row with, as Space does.
fn mark<'a>(at: usize, marked: bool, tokens: &'static Tokens) -> Element<'a, Message> {
    let sign: Element<'a, Message> = if marked {
        glyph(Icon::Confirm, tokens.text)
    } else {
        Space::new().into()
    };
    let boxed = container(sign)
        .center(MARK_WIDTH - 4.0)
        .style(move |_| theme::panel(tokens, false));
    // focus-ring: pointer only (Space marks the row of the list, which is one stop)
    mouse_area(container(boxed).width(MARK_WIDTH))
        .on_press(wrap(ScanMsg::Mark(at)))
        .into()
}

fn glyph<'a>(icon: Icon, color: iced::Color) -> Element<'a, Message> {
    text(icon.glyph())
        .font(icon::FONT)
        .size(12)
        .color(color)
        .into()
}

/// The result's word; a finding with a sign before it.
fn result<'a>(result: &ScanResult, tokens: &'static Tokens) -> Element<'a, Message> {
    let word = line(texts::result(result));
    let said: Element<'a, Message> = match result {
        ScanResult::Found { .. } => row![
            glyph(Icon::Stop, tokens.status.danger),
            word.font(theme::UI_FONT_STRONG).color(tokens.status.danger),
        ]
        .spacing(4)
        .align_y(Alignment::Center)
        .into(),
        ScanResult::Unchecked { .. } => word.into(),
        ScanResult::Clear => word.color(tokens.text_secondary).into(),
    };
    container(said).width(RESULT_WIDTH).clip(true).into()
}

/// The question before the recycle bin, or the report's path.
fn asked<'a>(window: &'a ResultsWindow, ask: &'a Ask) -> Element<'a, Message> {
    let cancel = || {
        layout::secondary_icon_button(
            Icon::Close,
            t!("scan.trash.no"),
            Some(wrap(ScanMsg::Dismiss)),
        )
    };
    match ask {
        Ask::Trash => {
            let count = format::count(window.marked.len() as u64);
            let yes = layout::secondary_icon_button(
                Icon::Delete,
                t!("scan.trash.yes"),
                Some(wrap(ScanMsg::Trash)),
            );
            let asked = column![
                fit::prose(t!("scan.trash.question", count = count)),
                fit::prose(t!("scan.trash.help")),
                layout::button_row(None, [yes, cancel()], []),
            ]
            .spacing(6);
            settle::question(("trash", window.marked.len()), asked)
        }
        Ask::Save(path) => {
            // field-label: its caption stands before it (`layout::captioned_beside`)
            let field = text_input("", path)
                .id(PATH_FIELD)
                .on_input(|path| wrap(ScanMsg::SavePath(path)))
                .on_submit(wrap(ScanMsg::Save))
                .style(theme::text_field)
                .font(theme::UI_FONT)
                .size(theme::TEXT_SIZE)
                .padding([5, 8]);
            let field = container(layout::captioned_beside(t!("scan.save.path"), field));
            let named = !path.trim().is_empty();
            let save = layout::secondary_icon_button(
                Icon::Save,
                t!("scan.save.now"),
                named.then(|| wrap(ScanMsg::Save)),
            );
            row![field.width(Length::Fill)]
                .push(browse::button(PathField::ScanReport, path, true))
                .push(save)
                .push(cancel())
                .spacing(8)
                .align_y(Alignment::Center)
                .into()
        }
    }
}

/// Go to file, the recycle bin and the report at the left, Close at the right. While the window
/// asks, the question's own buttons answer.
fn buttons(window: &ResultsWindow) -> Element<'_, Message> {
    let free = window.ask.is_none();
    let goto = layout::secondary_icon_button(
        Icon::GoTo,
        t!("scan.goto"),
        (free && window.current().is_some()).then(|| wrap(ScanMsg::GoTo)),
    );
    let trash = layout::secondary_icon_button(
        Icon::Delete,
        t!("scan.trash"),
        (free && window.trash_ready()).then(|| wrap(ScanMsg::AskTrash)),
    );
    let save = layout::secondary_icon_button(
        Icon::Save,
        t!("scan.save"),
        free.then(|| wrap(ScanMsg::AskSave)),
    );
    let close =
        layout::primary_icon_button(Icon::Close, t!("scan.close"), Some(wrap(ScanMsg::Close)));
    layout::button_row(Some(close), [], [goto, trash, save])
}
