//! Drawing the Themes tab (RC-100-50): the theme of each mode, the list of themes with a tile of
//! each one's colours, the buttons, the file, the question of an import's name and the last note -
//! the questions before a delete and an export over a file under what asked them (`question.rs`) -,
//! then the themes of the WSL distributions on Windows (`wsl.rs`, RC-100-56) and the colours by
//! file type. While a theme is edited the editor takes the tab (`editor_view.rs`). Every control
//! is a stop of the dialog's focus ring.

use std::fmt;

use iced::{
    Alignment, Element, Length,
    widget::{Column, button, column, container, mouse_area, row},
};
use rc_engine::settings::{
    THEME_DARK_KEY, THEME_LIGHT_KEY,
    themes::{Theme, ThemesState},
};
use rcubes::{float::Select, focus::Marked, input};

use super::{
    ConflictChoice, ThemesMsg, ThemesPage,
    actions::shown_name,
    editor_view,
    menu::{self, MenuMsg},
    page_message,
    question::{self, Question},
    usage::{self, Environment},
    wsl,
};
use crate::{
    app::{
        Message,
        browse::{self, PathField},
        settings::{
            SettingsMessage,
            draft::Draft,
            view::{hint, label},
            wrap,
        },
    },
    i18n::{lookup, t},
    theme::{
        self, Tokens,
        ellipsis::middle_ellipsis,
        fit::tip,
        focus,
        icon::Icon,
        layout::{self, primary_icon_button, secondary_icon_button},
        settle,
        themes::seen,
    },
};

/// The tags a row shows before "+n".
const SHOWN_TAGS: usize = 3;
/// The widest a tag's text is before it is shortened in the middle.
const TAG_WIDTH: f32 = 140.0;
/// The size of a tag's text (`hint`'s).
const TAG_TEXT: f32 = 12.0;
/// The height of a tag's pill, for its round ends.
const TAG_HEIGHT: f32 = 18.0;

/// A theme in a mode's pick list: its id, shown by its name.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Choice {
    id: String,
    name: String,
}

impl fmt::Display for Choice {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.name)
    }
}

fn choice(theme: &Theme) -> Choice {
    Choice {
        id: theme.id.clone(),
        name: shown_name(theme).to_owned(),
    }
}

/// The theme of the light or the dark mode: a pick list of that mode's themes.
fn mode_pick<'a>(
    state: &'a ThemesState,
    draft: &'a Draft,
    dark: bool,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let key = if dark {
        THEME_DARK_KEY
    } else {
        THEME_LIGHT_KEY
    };
    let options: Vec<Choice> = state
        .themes
        .iter()
        .filter(|theme| theme.dark == dark)
        .map(choice)
        .collect();
    let chosen = usage::mode_theme(draft, state, dark);
    let selected = options.iter().find(|option| option.id == chosen).cloned();
    let edit = move |option: Choice| wrap(SettingsMessage::Edit(key, option.id));
    let moves = focus::moves(&options, selected.as_ref(), &edit);
    let (title, help) = if dark {
        (
            t!("setting.appearance.theme_dark"),
            t!("setting.appearance.theme_dark.help"),
        )
    } else {
        (
            t!("setting.appearance.theme_light"),
            t!("setting.appearance.theme_light.help"),
        )
    };
    let list = Select::new(title, options, selected, edit)
        .look(theme::cubes::window_choice())
        .width(240);
    column![
        label(title),
        focus::Stop::pick(list, key, moves),
        hint(help, tokens),
    ]
    .spacing(4)
    .into()
}

/// A small square of a colour (RC-120-31: the settings' one).
pub(super) use crate::app::settings::view::swatch;

/// A theme's tile: its window, lists, accent, marks and terminal side by side.
fn tile<'a>(theme: &Theme, tokens: &'static Tokens) -> Element<'a, Message> {
    let look = theme::themes::look(theme);
    let colours = [
        look.window,
        look.list_fill,
        seen(look, "cursor_fill").unwrap_or(look.accent),
        look.accent,
        look.marked,
        look.terminal.background,
    ];
    let mut strip = row![].spacing(2);
    for colour in colours {
        strip = strip.push(swatch(colour, 12.0, tokens));
    }
    strip.into()
}

/// The tags of the environments that use a theme (RC-110-09): the first few, then "+n"; the whole
/// list in a tooltip where one is left out or shortened.
fn tags<'a>(used: &[Environment], tokens: &'static Tokens) -> Option<Element<'a, Message>> {
    if used.is_empty() {
        return None;
    }
    let chip = |text: String| {
        container(hint(text, tokens))
            .padding([0, 6])
            .style(move |_| theme::badge(tokens, TAG_HEIGHT))
    };
    let names: Vec<String> = used.iter().map(Environment::tag).collect();
    let mut cut = names.len() > SHOWN_TAGS;
    let mut strip = row![].spacing(4).align_y(Alignment::Center);
    for name in names.iter().take(SHOWN_TAGS) {
        let shown = middle_ellipsis(name, TAG_WIDTH, TAG_TEXT).into_owned();
        cut |= shown != *name;
        strip = strip.push(chip(shown));
    }
    if names.len() > SHOWN_TAGS {
        let more = t!(
            "settings.themes.used_more",
            count = names.len() - SHOWN_TAGS
        );
        strip = strip.push(chip(more));
    }
    Some(if cut {
        tip(strip, names.join(", "), tokens)
    } else {
        strip.into()
    })
}

/// The list of every theme: its tile, its name, the environments that use it, its mode and
/// whether it is built in; the arrows mark the one before and after, a right click opens the row's
/// menu (RC-110-09).
fn list<'a>(
    page: &'a ThemesPage,
    state: &'a ThemesState,
    draft: &'a Draft,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let ids: Vec<String> = state.themes.iter().map(|theme| theme.id.clone()).collect();
    let mut rows = Column::new().spacing(2);
    for theme in &state.themes {
        let marked = page.selected.as_deref() == Some(theme.id.as_str());
        let mode = if theme.dark {
            t!("settings.themes.dark")
        } else {
            t!("settings.themes.light")
        };
        let kind = if theme.builtin {
            t!("settings.themes.builtin")
        } else {
            t!("settings.themes.own")
        };
        let used = usage::used_by(theme, draft, state, wsl::SHOWN);
        let line = row![
            tile(theme, tokens),
            label(shown_name(theme)).width(Length::Fill),
        ]
        .push(tags(&used, tokens))
        .push(hint(mode, tokens).width(60))
        .push(hint(kind, tokens).width(80))
        .spacing(10)
        .align_y(Alignment::Center);
        let entry = button(line)
            .width(Length::Fill)
            .padding([4, 8])
            .style(move |_, status| theme::page_entry(tokens, marked, status))
            .on_press(page_message(ThemesMsg::Choose(theme.id.clone())));
        let open = page_message(ThemesMsg::Menu(MenuMsg::Open(theme.id.clone())));
        rows = rows
            .push(container(mouse_area(entry).on_right_press(open)).id(menu::row_id(&theme.id)));
    }
    // While the menu is open the arrows are its own, not the list's.
    let moves = if page.menu.is_some() {
        (None, None)
    } else {
        let choose = |id: String| page_message(ThemesMsg::Choose(id));
        focus::moves(&ids, page.selected.as_ref(), &choose)
    };
    focus::Stop::pick(rows.width(Length::Fill), menu::LIST_STOP, moves)
        .id(menu::LIST_STOP)
        .into()
}

/// New, Duplicate, Rename, Edit and Delete - or the new name's field while one is renamed.
fn buttons<'a>(page: &'a ThemesPage, tokens: &'static Tokens) -> Element<'a, Message> {
    let ready = !page.busy;
    let on = |enabled: bool, message: ThemesMsg| (ready && enabled).then(|| page_message(message));
    let marked = page.marked();
    let own = marked.is_some_and(|theme| !theme.builtin);
    let in_use = marked.is_some_and(|theme| page.chosen(&theme.id));
    if let Some(name) = &page.renaming {
        return row![
            layout::captioned_beside(
                t!("settings.themes.name"),
                input::field(Marked::parse(t!("settings.themes.name")), name)
                    .look(theme::cubes::window_field())
                    .on_input(|text| page_message(ThemesMsg::RenameText(text)))
                    .on_submit(page_message(ThemesMsg::RenameDone))
                    .width(280),
            ),
            primary_icon_button(
                Icon::Confirm,
                t!("settings.themes.rename_done"),
                on(true, ThemesMsg::RenameDone)
            ),
            secondary_icon_button(
                Icon::Close,
                t!("settings.themes.rename_cancel"),
                Some(page_message(ThemesMsg::RenameCancel))
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into();
    }
    let mut block = Column::new().spacing(4).push(
        row![
            secondary_icon_button(
                Icon::Add,
                t!("settings.themes.new"),
                on(true, ThemesMsg::New)
            ),
            secondary_icon_button(
                Icon::Copy,
                t!("settings.themes.duplicate"),
                on(marked.is_some(), ThemesMsg::Duplicate)
            ),
            secondary_icon_button(
                Icon::Rename,
                t!("settings.themes.rename"),
                on(own, ThemesMsg::Rename)
            ),
            secondary_icon_button(
                Icon::Edit,
                t!("settings.themes.edit"),
                on(own, ThemesMsg::Edit)
            ),
            secondary_icon_button(
                Icon::Delete,
                t!("settings.themes.delete"),
                on(own && !in_use && page.question.is_none(), ThemesMsg::Delete)
            ),
        ]
        .spacing(8),
    );
    if own && in_use {
        block = block.push(hint(t!("settings.themes.in_use"), tokens));
    }
    if marked.is_some_and(|theme| theme.builtin) {
        block = block.push(hint(t!("settings.themes.builtin_hint"), tokens));
    }
    block.into()
}

/// The file Import reads and Export writes, with Browse... where the system has a dialog.
fn file_row<'a>(page: &'a ThemesPage, tokens: &'static Tokens) -> Element<'a, Message> {
    let ready = !page.busy;
    let on = |message: ThemesMsg| ready.then(|| page_message(message));
    let export = (page.marked().is_some() && page.question.is_none()).then_some(ThemesMsg::Export);
    column![
        label(t!("settings.themes.file")),
        row![
            input::field(t!("settings.themes.file"), &page.file)
                .placeholder(t!("settings.themes.file_placeholder"))
                .look(theme::cubes::window_field())
                .on_input(|text| page_message(ThemesMsg::File(text)))
                .width(Length::Fill),
        ]
        .push(browse::button(PathField::ThemeFile, &page.file, ready))
        .push(secondary_icon_button(
            Icon::Import,
            t!("settings.themes.import"),
            on(ThemesMsg::Import)
        ))
        .push(secondary_icon_button(
            Icon::Export,
            t!("settings.themes.export"),
            export.and_then(on)
        ))
        .spacing(6)
        .align_y(Alignment::Center),
        hint(t!("settings.themes.file_help"), tokens),
    ]
    .spacing(4)
    .into()
}

/// The question when an import's name is taken: replace that theme, take another name, or stop.
fn conflict(page: &ThemesPage) -> Option<Element<'_, Message>> {
    let conflict = page.conflict.as_ref()?;
    let ask = |choice| Some(page_message(ThemesMsg::Conflict(choice)));
    Some(settle::question(
        &conflict.existing.name,
        column![
            label(t!(
                "settings.themes.conflict",
                name = conflict.existing.name.as_str()
            )),
            row![
                secondary_icon_button(
                    Icon::Swap,
                    t!("settings.themes.conflict_replace"),
                    ask(ConflictChoice::Replace)
                ),
                secondary_icon_button(
                    Icon::Rename,
                    t!("settings.themes.conflict_rename"),
                    ask(ConflictChoice::Rename)
                ),
                secondary_icon_button(
                    Icon::Close,
                    t!("settings.themes.conflict_cancel"),
                    ask(ConflictChoice::Cancel)
                ),
            ]
            .spacing(8),
        ]
        .spacing(6),
    ))
}

/// The Themes tab: the editor while a theme is edited, else the modes, the list, the buttons, the
/// file, the question, the note, the WSL distributions' themes and the colours by file type.
pub fn view<'a>(
    page: &'a ThemesPage,
    draft: &'a Draft,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    if let Some(editor) = &page.editor {
        return editor_view::view(editor, page.busy, tokens);
    }
    let Some(state) = &page.state else {
        return label(t!("settings.loading")).into();
    };
    let card = |question: &'a Question| question::card(page, question, draft, state, tokens);
    let (delete, overwrite) = match &page.question {
        Some(question @ Question::Delete { .. }) => (Some(card(question)), None),
        Some(question @ Question::Overwrite(_)) => (None, Some(card(question))),
        None => (None, None),
    };
    let mut body = Column::new()
        .spacing(16)
        .push(
            row![
                mode_pick(state, draft, false, tokens),
                mode_pick(state, draft, true, tokens)
            ]
            .spacing(24),
        )
        .push(
            column![
                label(t!("settings.themes.list")),
                list(page, state, draft, tokens),
                hint(t!("settings.themes.list_help"), tokens),
                buttons(page, tokens),
            ]
            .push(delete)
            .spacing(6),
        )
        .push(file_row(page, tokens))
        .push(overwrite)
        .push(conflict(page));
    if let Some((note, error)) = &page.note {
        let colour = if *error {
            tokens.status.danger
        } else {
            tokens.text_secondary
        };
        body = body.push(label(note.as_str()).color(colour));
    }
    if wsl::SHOWN {
        body = body.push(wsl::section(&page.distros, state, draft, tokens));
    }
    body.push(
        column![
            label(lookup("setting.colours.rules")),
            super::super::colours_page::rules(draft, tokens),
            hint(lookup("setting.colours.rules.help"), tokens),
        ]
        .spacing(4),
    )
    .into()
}
