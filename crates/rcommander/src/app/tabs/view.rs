//! Drawing the tab rows, the popups and the hotlist dialog - a card over the main window, or a
//! window of its own (RC-080-23, `dialog_windows.rs`).

use iced::{
    Alignment, Element, Length,
    mouse::Interaction,
    widget::{Space, button, center, column, container, mouse_area, opaque, row, stack},
};
use rc_engine::{PanelId, TabId, TabView, shown_path};
use rcubes::{
    float::Select,
    focus::Marked,
    input,
    list::{Event, Keys, List},
    tabs::{Tab, Tabs},
};

use super::{TabsMessage, editor::HotlistEditor, popup_view, root};
use crate::{
    app::{App, Message, dialog_windows::DialogWindow},
    i18n::t,
    theme::{
        self, Tokens, fit, focus,
        fonts::{self, AreaFont},
        layout,
    },
};

/// A tab's title is a point smaller than the list it belongs to (12 beside the default 13).
const SMALLER: f32 = 1.0;
/// A tab's title is shortened in the middle beyond this width, at the default list font.
const TAB_TITLE_WIDTH: f32 = 160.0;
/// The indentation of one hotlist level.
const INDENT: f32 = 14.0;

fn wrap(message: TabsMessage) -> Message {
    Message::Tabs(message)
}

/// `panel`'s tab row, when it has two tabs or more or one that shows files as root: as many tabs as fit the panel's width, the
/// active one always among them, then `»` listing them all when some are left out (RC-010-21). It
/// is the block of rCubes: a click shows a tab, a middle click closes it, one dragged goes where a
/// bar marks its place (RC-010-24).
pub(in crate::app) fn tab_bar<'a>(
    app: &'a App,
    panel: PanelId,
    tokens: &'static Tokens,
) -> Option<Element<'a, Message>> {
    let strip = &app.tabs.strips[panel.index()];
    // A tab of its own only for its shield (RC-120-78).
    if strip.len() < 2 && !strip.iter().any(root::is_root) {
        return None;
    }
    let shown = strip.iter().find(|tab| tab.active).or(strip.first())?.id;
    let font = tab_font();
    let tabs = strip
        .iter()
        .map(|tab| {
            // Each tab in the theme of its own place: the active one in its panel's, another
            // on a server in that connection's (RC-100-51).
            let look = if tab.active {
                tokens
            } else {
                theme::themes::of_path(&tab.path, app.dark)
            };
            folder_tab(tab, font, look)
        })
        .collect();
    let mut bar = Tabs::new(t!("tabs.name"), tabs, shown, move |tab| {
        wrap(TabsMessage::Select(panel, tab))
    })
    .on_close_without_cross(move |tab| wrap(TabsMessage::Close(panel, tab)))
    .on_menu(move |tab| wrap(TabsMessage::Menu(panel, tab)))
    .on_more(t!("tabs.more"), wrap(TabsMessage::List(panel)))
    .look(theme::cubes::folder_tabs(tokens, font));
    if !app.tabs.no_drag {
        bar = bar.on_move(move |tab, to| wrap(TabsMessage::Move(panel, tab, to)));
    }
    Some(container(bar).padding([0, 8]).into())
}

/// A tab's font: the list's (RC-010-17), a point smaller.
fn tab_font() -> AreaFont {
    let list = fonts::list();
    AreaFont {
        size: list.size - SMALLER,
        ..list
    }
}

/// `tab` in the colours of `tokens`: a long folder name keeps its start and end and has the whole
/// path as its tooltip (owner, 2026-10-18); the lock mark stays whole.
fn folder_tab<'a>(
    tab: &TabView,
    font: AreaFont,
    tokens: &'static Tokens,
) -> Tab<'a, TabId, Message> {
    let list = fonts::list();
    let name = font.shorten(&tab.title, TAB_TITLE_WIDTH * list.column_scale());
    let shortened = name != tab.title.as_str();
    let title = if tab.locked {
        t!("tabs.locked", title = name)
    } else {
        name.into_owned()
    };
    let path = shortened.then(|| shown_path(&tab.path).display().to_string());
    let mut face =
        Tab::new(tab.id, title).style(move |_, status| theme::cubes::folder_tab(tokens, status));
    if let Some(shield) = root::shield(tab, font, tokens) {
        face = face.sign(shield);
    }
    match root::tip(tab, path) {
        Some(tip) => face.hint(theme::ellipsis::visible_lines(&tip)),
        None => face,
    }
}

/// `base` with the open popup or the hotlist dialog over it.
pub(in crate::app) fn with_tabs_overlay<'a>(
    app: &'a App,
    base: Element<'a, Message>,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    // In a window of its own (RC-080-23), the hotlist dialog draws there.
    let editor = app.tabs.editor.as_ref();
    if let Some(editor) = editor.filter(|_| !app.windowed(DialogWindow::Hotlist)) {
        // Marked as a dialog card: Tab walks its focus ring (`app/field_walk.rs`).
        let card = container(editor_card(editor, tokens))
            .id(theme::DIALOG_ID)
            .padding(16)
            .width(720)
            .height(480)
            .style(move |_| theme::dialog(tokens));
        let layer = center(card).style(move |_| theme::backdrop(tokens));
        return stack![base, opaque(layer)].into();
    }
    let Some(popup) = &app.tabs.popup else {
        return base;
    };
    popup_view::over(base, popup, tokens)
}

fn editor_card<'a>(editor: &'a HotlistEditor, tokens: &'static Tokens) -> Element<'a, Message> {
    column![
        Message::titled_head(t!("hotlist.dialog_title")).view(tokens),
        editor_body(editor, tokens),
    ]
    .spacing(12)
    .into()
}

/// The hotlist dialog's list, fields and buttons: on its card, or filling a window of its own.
pub(in crate::app) fn editor_body<'a>(
    editor: &'a HotlistEditor,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let items = &editor.items;
    let cells = move |index: usize| -> Element<'a, Message> {
        let item = &items[index];
        let label = if item.folder {
            t!("hotlist.folder_row", name = item.name)
        } else {
            item.name.clone()
        };
        let depth = editor.depths.get(index).copied().unwrap_or_default();
        let line = row![
            Space::new().width(INDENT * depth as f32),
            fit::line(label).width(Length::Fill),
        ]
        .padding([0, 8])
        .align_y(Alignment::Center);
        let face = container(line)
            .height(theme::ROW_HEIGHT)
            .width(Length::Fill)
            .align_y(Alignment::Center)
            .clip(true);
        // The list would choose a row with the right button too, and what is typed in the fields
        // would be gone (owner, 2026-12-31): the row keeps that press to itself.
        // focus-ring: pointer only (a row of the hotlist entries pick stop)
        mouse_area(face)
            .interaction(Interaction::Pointer)
            .on_right_press(Message::Press)
            .into()
    };
    let at = move |id: i64| items.iter().position(|item| item.id == id);
    let keys = Keys::new(items.len(), move |index| items[index].id);
    let name = move |index: usize| items[index].name.clone();
    let rows = List::new("hotlist.entries", keys, &editor.chosen, name, cells)
        .single()
        .stays()
        .look(theme::cubes::lists::hotlist(tokens))
        .on_event(move |event| {
            let chosen = match event {
                Event::Click { key, .. } | Event::Open(key) => at(key),
                // The arrows are the stop's and nothing is dragged, so no other event comes.
                _ => None,
            };
            // Every button that goes down sends the other one already.
            chosen.map_or(Message::Press, |index| wrap(TabsMessage::Choose(index)))
        });
    let list = container(rows)
        .width(Length::FillPortion(1))
        .height(Length::Fill)
        .style(move |_| theme::panel(tokens, false));
    // The entries are one stop of the focus ring; the arrows choose (RC-080-16).
    let chosen = editor.chosen.cursor().and_then(|id| at(*id));
    let indices: Vec<usize> = (0..editor.items.len()).collect();
    let list = focus::pick(
        list,
        "hotlist.entries",
        &indices,
        chosen.as_ref(),
        |index| wrap(TabsMessage::Choose(index)),
    );
    let chosen = editor.chosen_item();
    let entry = chosen.is_some_and(|item| !item.folder);
    let field = |label: &'static str, value: &'a str, on: fn(String) -> TabsMessage, enabled| {
        let mut input = input::field(Marked::parse(label), value).look(theme::cubes::field());
        if enabled {
            input = input.on_input(move |text| wrap(on(text)));
        }
        column![
            layout::caption(label, None),
            layout::keyed(focus::Stop::field(input, label), label)
        ]
        .spacing(4)
    };
    let mut form = column![
        field(
            t!("hotlist.name"),
            &editor.name,
            TabsMessage::Name,
            chosen.is_some()
        ),
        field(t!("hotlist.path"), &editor.path, TabsMessage::Path, entry),
        field(
            t!("hotlist.target"),
            &editor.target,
            TabsMessage::Target,
            entry
        ),
        row![
            action(t!("hotlist.save"), chosen.map(|_| TabsMessage::Save)),
            action(t!("hotlist.up"), chosen.map(|_| TabsMessage::Up)),
            action(t!("hotlist.down"), chosen.map(|_| TabsMessage::Down)),
            action(t!("hotlist.delete"), chosen.map(|_| TabsMessage::Delete)),
        ]
        .spacing(6),
    ]
    .spacing(10)
    .width(Length::FillPortion(1));
    if chosen.is_some() {
        let folders = editor.folders();
        let current = editor.chosen_folder();
        let choose = |choice| wrap(TabsMessage::MoveTo(choice));
        let moves = focus::moves(&folders, current.as_ref(), &choose);
        let label = t!("hotlist.move_to");
        let move_to = Select::new(Marked::parse(label), folders, current, choose)
            .look(theme::cubes::choice())
            .width(Length::Fill);
        let move_to = layout::keyed(focus::Stop::pick(move_to, label, moves), label);
        form = form.push(column![layout::caption(label, None), move_to].spacing(4));
    }
    let buttons = row![
        action(
            t!("hotlist.add_current_button"),
            Some(TabsMessage::AddCurrent)
        ),
        action(t!("hotlist.new_folder"), Some(TabsMessage::AddFolder)),
        Space::new().width(Length::Fill),
        action(t!("hotlist.close"), Some(TabsMessage::CloseEditor)),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    let mut body = column![row![list, form].spacing(12).height(Length::Fill)];
    if let Some(question) = editor.question() {
        let answer = |yes| wrap(TabsMessage::ConfirmDelete(yes));
        body = body.push(layout::delete_question(question, answer, tokens));
    }
    body.push(buttons).spacing(12).height(Length::Fill).into()
}

/// A button that sends `message`, greyed without one; a stop of the focus ring with the access
/// key its label marks.
fn action<'a>(label: &'a str, message: Option<TabsMessage>) -> Element<'a, Message> {
    let look = theme::cubes::button(button::secondary).padding([5, 12]);
    layout::dialog_stop(None, label, look, message.map(wrap)).into()
}
