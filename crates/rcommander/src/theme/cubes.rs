//! rCommander's look for the blocks it takes from rCubes (RC-130-109): each keeps the colours,
//! distances and habits that `docs/design.md` gives it. The helpers of this folder - `layout`,
//! `fit`, `focus` - put them on; nothing else names a look.
//!
//! The focus ring, the access keys and Tab stay with `theme::focus` and `theme::mnemonic`: a block
//! takes no keyboard of its own ([`Focus::Program`]), its helper wraps it in a stop.

pub mod bars;
pub mod lists;

use std::time::Duration;

use iced::{
    Background, Border, Color, Element, Length, Theme, border,
    widget::{self, checkbox, container, overlay::menu, pick_list, radio},
};
use rcubes::{
    icon::Glyph,
    look::{
        self, Focus, MenuStyle, Place, SpinnerStyle, TabStatus, TabStyle, TabsStyle, TitleStatus,
        TitleStyle,
    },
    notice::{self, Amount, Progress},
    text::Cut,
};

use super::{
    LARGE_DIALOG_MARGIN, ROW_HEIGHT, TEXT_SIZE, Tokens, UI_FONT, backdrop, dialog,
    fonts::AreaFont,
    icon::{self, Icon},
    layout::{self, BUTTON_PADDING, CLOSE_PADDING, DIALOG_PADDING, ICON_SPACING},
    mnemonic, text_field,
};

/// The box of a dialog's checkbox (`docs/design.md`: 14, its label at 13), 8 before its label.
const CHECK_SIZE: f32 = 14.0;
/// The side of the circle that turns while something runs, about a line of text, and its line.
const SPINNER: (f32, f32) = (14.0, 2.0);
/// Left and right of an entry's words in a menu, and between them and its key.
const MENU_SIDES: f32 = 10.0;
const MENU_KEYS: f32 = 16.0;
/// The window's padding round its content (`app/view.rs`), which its menus keep too.
const WINDOW_PADDING: f32 = 8.0;
/// Behind the check mark of an entry.
const MENU_MARK: f32 = 9.0;

impl From<Icon> for Glyph {
    fn from(icon: Icon) -> Self {
        Self {
            code: icon.glyph(),
            font: icon::FONT,
        }
    }
}

/// A button in `style`, as a dialog has them.
pub fn button(style: fn(&Theme, widget::button::Status) -> widget::button::Style) -> look::Button {
    let look = look::Button::new(style)
        .padding(BUTTON_PADDING)
        .text(TEXT_SIZE)
        .font(UI_FONT)
        .icon(icon::SIZE, ICON_SPACING)
        .focus(Focus::Program);
    if mnemonic::shown() {
        look.letters()
    } else {
        look
    }
}

/// The X of a dialog's head, as high as a line of text and no stop of the keyboard.
pub fn close(tokens: &'static Tokens) -> look::Button {
    look::Button::new(move |_, status| layout::close_style(tokens, status))
        .padding(CLOSE_PADDING)
        .text(TEXT_SIZE)
        .icon(icon::SIZE, 0.0)
        .focus(Focus::Program)
}

/// A dialog's card over the dimmed window, with a border in the danger colour while `warning`. The
/// keys stay the program's (`app/field_walk.rs`).
pub fn frame(tokens: &'static Tokens, warning: bool) -> look::Dialog {
    let card = move |_: &Theme| {
        let mut style = dialog(tokens);
        if warning {
            style.border = style.border.width(2.0).color(tokens.status.danger);
        }
        style
    };
    look::Dialog::new(card)
        .behind(move |_| backdrop(tokens))
        .padding(DIALOG_PADDING)
        .margin(LARGE_DIALOG_MARGIN)
        .focus(Focus::Program)
}

/// A checkbox of a dialog.
pub fn check() -> look::Tick {
    window_check()
        .size(CHECK_SIZE)
        .text(TEXT_SIZE)
        .font(UI_FONT)
}

/// A checkbox as large as iced's own, its label in the text of the window.
pub fn window_check() -> look::Tick {
    let look = look::Tick::checkbox(checkbox::primary)
        .tells_all()
        .focus(Focus::Program);
    if mnemonic::shown() {
        look.letters()
    } else {
        look
    }
}

/// A text field of a dialog. Its label stands beside or over it as a text of its own
/// (`layout::captioned`); the name it is made with is for whoever cannot see it.
pub fn field() -> look::Field {
    window_field().padding([5, 8]).text(TEXT_SIZE).font(UI_FONT)
}

/// A text field in the text of the window, with the padding of iced's own.
pub fn window_field() -> look::Field {
    look::Field::new(text_field)
        .place(Place::Hidden)
        .focus(Focus::Program)
}

/// The options of a dialog, as large as its checkboxes.
pub fn options() -> look::Radio {
    setting_options()
        .size(CHECK_SIZE)
        .text(TEXT_SIZE)
        .font(UI_FONT)
}

/// The options of a setting, in the text of the window.
pub fn setting_options() -> look::Radio {
    look::Radio::new(radio::default).focus(Focus::Program)
}

/// A pick list of a dialog.
pub fn choice() -> look::Select {
    window_choice().text(TEXT_SIZE)
}

/// A pick list in the text of the window.
pub fn window_choice() -> look::Select {
    look::Select::new(pick_list::default, menu::default).focus(Focus::Program)
}

/// A menu: the dialog's card, an entry as high as a row and filled under the pointer and the
/// keyboard; it acts when the button goes down, and a click beside it only closes it.
pub fn menu(tokens: &'static Tokens) -> look::Menu {
    menu_on(tokens, tokens.list_text, Color::TRANSPARENT)
}

/// [`menu`] with words in `text`, whose entry that is on has the ground `on` where it has no tick.
fn menu_on(tokens: &'static Tokens, text: Color, on: Color) -> look::Menu {
    let style = move |theme: &Theme| MenuStyle {
        card: dialog(tokens),
        text,
        keys: tokens.text_secondary,
        tick: tokens.text,
        lit: tokens.cursor_fill,
        lit_text: tokens.cursor_text,
        lit_border: Border::default().rounded(4),
        disabled: tokens.text_secondary,
        heading: tokens.text_secondary,
        line: tokens.stroke,
        on,
        on_text: text,
        ..MenuStyle::of(theme)
    };
    look::Menu::new(style)
        .row(ROW_HEIGHT, MENU_SIDES)
        .text(TEXT_SIZE)
        .font(UI_FONT)
        .keys_gap(MENU_KEYS)
        .icon(TEXT_SIZE, MENU_MARK)
        .signs(Icon::Confirm, sign('\u{203a}'))
        .on_press()
        .right_click_stays()
        .first_letters()
}

/// A character of the interface's font as a sign.
pub fn sign(code: char) -> Glyph {
    Glyph {
        code,
        font: UI_FONT,
    }
}

/// [`menu`] of places, tabs or views: the one shown has a ground of its own in place of a tick, and
/// the keyboard begins on it.
pub fn place_menu(tokens: &'static Tokens) -> look::Menu {
    menu_on(tokens, tokens.text, tokens.selected_fill)
        .row(ROW_HEIGHT, PLACE_SIDES)
        .without_ticks()
        .at_ticked()
}

/// Beside the words of a row in the menus of drives, tabs and folders.
pub const PLACE_SIDES: f32 = 8.0;

/// The column of a drive's sign with the room behind it: 22 and 6.
pub const DRIVE_SIGN: f32 = 28.0;

/// [`menu`] of drives, a sign before each: the keyboard begins on the current one, which looks as
/// the others.
pub fn drive_menu(tokens: &'static Tokens) -> look::Menu {
    menu(tokens)
        .row(ROW_HEIGHT, PLACE_SIDES)
        .icon(TEXT_SIZE, DRIVE_SIGN - TEXT_SIZE)
        .without_ticks()
        .at_ticked()
}

/// The menu bar rCommander draws: titles as high as a row, the open one filled as strong as two
/// cursors over each other, and menus of [`menu`]'s look under them, whose submenus open in place.
pub fn menu_bar(tokens: &'static Tokens) -> look::MenuBar {
    let fill = Color {
        a: 1.0 - (1.0 - tokens.cursor_fill.a).powi(2),
        ..tokens.cursor_fill
    };
    let title = move |_: &Theme, status: TitleStatus| TitleStyle {
        ground: status.open.then_some(fill),
        border: Border::default().rounded(4),
        text: match status {
            TitleStatus { disabled: true, .. } => tokens.text_secondary,
            TitleStatus { open: true, .. } => tokens.cursor_text,
            _ => tokens.list_text,
        },
    };
    let menu = menu(tokens)
        .width(0.0, f32::INFINITY)
        .keys_column()
        .folds(sign('\u{25b8}'), sign('\u{25be}'))
        .lit_stays()
        .any_click_closes();
    let menu = if mnemonic::always() {
        menu.letters()
    } else {
        menu.letters_held()
    };
    let bar = look::MenuBar::new(title, menu)
        .title(ROW_HEIGHT, MENU_SIDES)
        .spacing(0.0)
        .menu_at(0.0, WINDOW_PADDING)
        .text(TEXT_SIZE)
        .font(UI_FONT);
    if mnemonic::always() {
        bar.letters()
    } else {
        bar
    }
}

/// The folder tabs over a list, in the list's font a little smaller. They take no keyboard:
/// Ctrl+Tab goes through them.
pub fn folder_tabs(tokens: &'static Tokens, font: AreaFont) -> look::Tabs {
    let row = move |_: &Theme| TabsStyle {
        line: tokens.stroke,
        place: tokens.accent,
    };
    look::Tabs::new(move |_, status| folder_tab(tokens, status), row)
        .text(font.size)
        .font(font.font)
        // The program shortens the titles.
        .widest(f32::INFINITY, Cut::Middle)
        .padding([5, 12])
        .icon(font.size, 3.0)
        .spacing(2.0)
        .mark(0.0)
        .line(0.0)
        .on_press()
        .tip(tip(tokens, Duration::ZERO))
        .focus(Focus::Program)
}

/// One of them: the chosen one in the list's colour with rounded top corners, as part of the list
/// under it; the others on the bar's colour, dimmed, filled while the pointer is on them.
pub fn folder_tab(tokens: &Tokens, status: TabStatus) -> TabStyle {
    let ground = if status.chosen {
        Some(tokens.surface)
    } else {
        (status.hovered || status.pressed).then_some(tokens.cursor_fill_inactive)
    };
    TabStyle {
        ground: ground.map(Background::Color),
        border: Border::default().rounded(border::top(6)),
        text: if status.chosen {
            tokens.text
        } else {
            tokens.text_secondary
        },
        ..TabStyle::default()
    }
}

/// The words that explain a control: on the dialog card, under the pointer alone, on one line. They
/// stay while it is pressed.
pub fn tip(tokens: &'static Tokens, delay: Duration) -> look::Tooltip {
    tip_on(move |_| dialog(tokens), TEXT_SIZE)
        .padding(6)
        .delay(delay)
}

/// [`tip`] of the drive bar and the button bar, on a card in their `style` with words of `size`.
pub fn bar_tip(style: impl Fn(&Theme) -> container::Style + 'static, size: f32) -> look::Tooltip {
    tip_on(style, size).padding([4, 8])
}

fn tip_on(style: impl Fn(&Theme) -> container::Style + 'static, size: f32) -> look::Tooltip {
    look::Tooltip::new(style)
        .text(size)
        .font(UI_FONT)
        .widest(f32::INFINITY)
        .delay(Duration::ZERO)
        .edge(0.0)
        .pointer_only()
        .stays()
}

/// The circle that turns while something runs, in `color`, beside the words that say what:
/// `name` is for whoever cannot see it.
pub fn spinner<'a, Message: 'a>(name: impl Into<String>, color: Color) -> Element<'a, Message> {
    let (size, line) = SPINNER;
    let style = move |_: &Theme| SpinnerStyle {
        arc: color,
        track: Color::TRANSPARENT,
        done: color,
    };
    let look = look::Spinner::new(style).size(size, line);
    notice::spinner(name).look(look).into()
}

/// The bar of a work named `name` of which `share` of 1 is done, `girth` high.
pub fn progress<'a, Message: Clone + 'a>(
    name: impl Into<String>,
    share: f32,
    girth: f32,
    length: impl Into<Length>,
) -> Element<'a, Message> {
    let look = look::Progress::new(super::progress)
        .girth(girth)
        .length(length);
    Progress::new(name, Amount::Part(share)).look(look).into()
}
